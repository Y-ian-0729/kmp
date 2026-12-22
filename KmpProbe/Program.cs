// KMP Probe - C#/.NET UIAutomation + WinRT OCR + Named Pipe
// 契约：snake_case（与 Rust 侧统一）；所有阶段有界超时 + 分级日志
// M2 第二轮：UIA 文本优先 + OCR 兜底并标注来源；放大前后留证；可证伪判据（允许判不可用）

using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.IO.Pipes;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Automation;
using Windows.Graphics.Imaging;
using Windows.Media.Ocr;
using Windows.Storage.Streams;

namespace KmpProbe;

class Program
{
    const string PIPE_NAME = "kmp-probe";
    const int MAX_PIPE_INSTANCES = 8;
    static int _aliveCount; // 当前存活实例数（pending 或连接中）
    const int UIA_TIMEOUT_MS = 1000;       // 读请求 + UIA 抓取看门狗
    const int OCR_TIMEOUT_MS = 5000;       // OCR 看门狗（含最多 2 次识别 + 预处理）
    const int CONNECT_TIMEOUT_MS = 500;    // 单个客户端连接等待

    // 统一 snake_case 序列化选项
    static readonly JsonSerializerOptions JsonOpts = new()
    {
        PropertyNamingPolicy = JsonNamingPolicy.SnakeCaseLower,
        DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull
    };

    [STAThread]
    static void Main(string[] args)
    {
        Console.OutputEncoding = Encoding.UTF8; // 正常显示中文日志
        if (args.Length > 0 && args[0] == "selftest") { RunSelfTest(); return; }

        Console.WriteLine("[PROBE] KMP 探针服务启动（并发多实例，每连接一个后台 Task）");
        Console.WriteLine($"[PROBE] 管道: \\\\.\\pipe\\{PIPE_NAME} 最大实例=8");
        Console.WriteLine("[PROBE] 文本取值策略：圈内真实选区优先，OCR 兜底");

        // 并发服务器：预挂 max 个接收实例以承接并发突发，处理放到独立后台 Task，
        // 因此"忙"不阻塞后续连接；连接结束（finally）时 re-arm 补满实例池。
        // 计数用 _aliveCount 兜底，绝不创建超出 max 的实例 → 无"管道忙碌"刷屏。
        for (int i = 0; i < MAX_PIPE_INSTANCES; i++) AcceptNext();
        Thread.Sleep(Timeout.Infinite);
    }

    // 保证存活实例数已满时不再新增；连接结束或被取消时补回一个。
    static void AcceptNext()
    {
        if (Interlocked.Increment(ref _aliveCount) > MAX_PIPE_INSTANCES) { Interlocked.Decrement(ref _aliveCount); return; }
        NamedPipeServerStream server;
        try { server = new NamedPipeServerStream(PIPE_NAME, PipeDirection.InOut, MAX_PIPE_INSTANCES, PipeTransmissionMode.Byte); }
        catch { Interlocked.Decrement(ref _aliveCount); return; }
        try
        {
            server.BeginWaitForConnection(ar =>
            {
                try { server.EndWaitForConnection(ar); }
                catch { try { server.Dispose(); } catch { } Interlocked.Decrement(ref _aliveCount); AcceptNext(); return; }
                Console.WriteLine("[PROBE] 已连接（后台处理）");
                _ = Task.Run(() =>
                {
                    try { HandleConnection(server); }
                    finally { Interlocked.Decrement(ref _aliveCount); AcceptNext(); }
                });
            }, null);
        }
        catch { Interlocked.Decrement(ref _aliveCount); try { server.Dispose(); } catch { } }
    }

    // 每个连接独立处理：读请求行循环 → 有界处理 → 写回
    static void HandleConnection(NamedPipeServerStream server)
    {
        using (server)
        {
            try
            {
                while (true)
                {
                    Console.WriteLine("[PROBE] 等待请求行（Read 逐字节）...");
                    string? line = ReadRawLine(server);
                    if (line == null) break;

                    Console.WriteLine($"[PROBE] 收到请求原始行: {line}");

                    var packet = HandleRequest(line);
                    var json = JsonSerializer.Serialize(packet, JsonOpts) + "\n";
                    var bytes = Encoding.UTF8.GetBytes(json);
                    server.Write(bytes, 0, bytes.Length);
                    server.Flush();
                    Console.WriteLine($"[PROBE] 已写入 ContextPacket ({bytes.Length} bytes)");
                    Console.WriteLine($"[PROBE] --- 载荷: {json.TrimEnd()}");
                }
            }
            catch (Exception ex)
            {
                Console.WriteLine($"[PROBE] 连接处理错误: {ex.Message}");
            }
        }
    }

    // 原生逐字节读行；EOF 返回 null
    static string? ReadRawLine(NamedPipeServerStream s)
    {
        var buf = new List<byte>();
        var one = new byte[1];
        while (true)
        {
            int n;
            try { n = s.Read(one, 0, 1); }
            catch (Exception ex) { Console.WriteLine($"[PROBE] Read 异常: {ex.Message}"); return null; }
            if (n <= 0) { Console.WriteLine("[PROBE] 读到 EOF"); return buf.Count == 0 ? null : Encoding.UTF8.GetString(buf.ToArray()); }
            buf.Add(one[0]);
            if (one[0] == (byte)'\n') break;
        }
        return Encoding.UTF8.GetString(buf.ToArray());
    }

    // 处理请求放进有界异步任务，看门狗保证不挂死
    static ContextPacket HandleRequest(string line)
    {
        var packet = new ContextPacket();
        var cts = new CancellationTokenSource(UIA_TIMEOUT_MS + OCR_TIMEOUT_MS);
        try
        {
            var task = Task.Run(() => ProcessRequest(line, packet, cts.Token));
            if (!task.Wait(TimeSpan.FromMilliseconds(UIA_TIMEOUT_MS + OCR_TIMEOUT_MS), cts.Token))
            {
                Console.WriteLine($"[PROBE] 处理超时放弃");
                packet.Error = "probe_timeout";
                cts.Cancel();
            }
        }
        catch (Exception ex)
        {
            Console.WriteLine($"[PROBE] 看门狗异常: {ex.Message}");
            packet.Error = "watchdog: " + ex.Message;
        }
        return packet;
    }

    /// 本地认字门控（纯函数，两个方向都有自检判据）。
    /// 返回 "off" / "uia" / "ocr" / "noimage"。
    ///
    /// 顺序即语义：**关闭优先于一切** —— 用户关了认字，就不该因为「UIA 恰好有文本」
    /// 而在日志里显示成 uia 分支（那样排查时会以为开关没生效）。
    static string OcrGate(bool ocrEnabled, bool hasUiaText, bool hasImage)
    {
        if (!ocrEnabled) return "off";
        if (hasUiaText) return "uia";
        if (hasImage) return "ocr";
        return "noimage";
    }

    static void ProcessRequest(string line, ContextPacket packet, CancellationToken ct)
    {
        ProbeRequest? request;
        try
        {
            request = JsonSerializer.Deserialize<ProbeRequest>(line, JsonOpts);
        }
        catch (Exception ex)
        {
            Console.WriteLine($"[PROBE] 反序列化失败: {ex.Message}");
            packet.Error = "parse: " + ex.Message;
            return;
        }

        if (request == null)
        {
            Console.WriteLine("[PROBE] 请求为空");
            packet.Error = "null request";
            return;
        }

        // 打点：打印解析后的实际值，证明契约绑定
        Console.WriteLine($"[PROBE] 解析后 bbox=({request.Bbox?.X},{request.Bbox?.Y},{request.Bbox?.W},{request.Bbox?.H}) img={request.ImagePath}");
        packet.Bbox = request.Bbox;
        packet.Ts = DateTimeOffset.UtcNow.ToUnixTimeMilliseconds();

        // 可控测试延迟开关：收到请求后阻塞若干秒，模拟"服务端忙"（真实重叠窗口用）
        if (request.TestDelayMs is int d && d > 0)
        {
            Console.WriteLine($"[PROBE][test] 模拟忙：本连接阻塞 {d}ms（不阻塞其他连接）");
            Thread.Sleep(d);
            Console.WriteLine("[PROBE][test] 阻塞结束（已释放本连接，其余连接并发未受影响）");
        }

        // 2. UIA 聚焦元素（带看门狗）——文本优先取得
        var tUia = Stopwatch.StartNew();
        packet.Focus = CaptureFocusedElementBounded(request.Bbox, ct);
        tUia.Stop();
        Console.WriteLine($"[PROBE] UIA 聚焦完成 {tUia.ElapsedMilliseconds}ms source={packet.Focus?.TextSource}");

        // 3. 本地认字（OCR）：受 ocr_enabled 开关门控（圈选改造 B3）。
        //    ⚠ 开关判断必须排在 hasUiaText 之前 —— 否则日志会写「UIA 已取到→跳过」，
        //      把「其实是开关关的」掩盖掉，两种原因在日志里就不可区分了。
        bool hasUiaText = !string.IsNullOrWhiteSpace(packet.Focus?.SelectedText);
        bool hasImage = !string.IsNullOrEmpty(request.ImagePath) && File.Exists(request.ImagePath);
        var gate = OcrGate(request.OcrEnabled, hasUiaText, hasImage);
        var tOcr = Stopwatch.StartNew();
        switch (gate)
        {
            case "off":
                // 关就是关：一个字节都不读，也不跑 WinRT / Paddle
                Console.WriteLine("[PROBE] 本地认字关闭（ocr_enabled=false）→ 跳过 WinRT/Paddle，不读图");
                break;
            case "uia":
                Console.WriteLine($"[PROBE] UIA 已取到文本，跳过 OCR 兜底 source={packet.Focus?.TextSource}");
                break;
            case "ocr":
                packet.Ocr = CaptureOcrBounded(request.ImagePath!, ct);
                break;
            default:
                Console.WriteLine($"[PROBE] 认字已开，但无 UIA 文本且无有效图片 → 跳过 OCR path={request.ImagePath}");
                break;
        }
        tOcr.Stop();
        Console.WriteLine($"[PROBE] OCR 阶段 {tOcr.ElapsedMilliseconds}ms gate={gate} ocr_enabled={request.OcrEnabled}");

        packet.ProbeMs = tUia.ElapsedMilliseconds + tOcr.ElapsedMilliseconds;
        Console.WriteLine($"[PROBE] 探针总耗时(墙钟, 不含管道/反序列化; UIA+OCR): {packet.ProbeMs}ms");
    }

    static FocusInfo? CaptureFocusedElementBounded(BBox? bounds, CancellationToken ct)
    {
        // UIA 需 STA；放到专用 STA 线程，用 Join 超时看门狗保证不挂死
        FocusInfo? result = null;
        var done = false;
        var sta = new Thread(() =>
        {
            try { result = CaptureFocusedElement(bounds); }
            catch (Exception ex) { Console.WriteLine($"[PROBE] UIA 线程异常: {ex.Message}"); }
            finally { done = true; }
        });
        sta.IsBackground = true;
        sta.SetApartmentState(ApartmentState.STA);
        sta.Start();

        if (!sta.Join(TimeSpan.FromMilliseconds(UIA_TIMEOUT_MS)) || !done)
        {
            Console.WriteLine($"[PROBE] UIA 超时放弃（>={UIA_TIMEOUT_MS}ms）");
            return null;
        }
        return result;
    }

    // UIA 与圈选框均使用屏幕像素。跨行选区必须每一行都落在圈内。
    static bool InCapture(BBox? box, double left, double top, double width, double height)
        => box is { W: > 0, H: > 0 } && width > 0 && height > 0
            && left >= box.X && top >= box.Y
            && left + width <= (double)box.X + box.W && top + height <= (double)box.Y + box.H;

    static FocusInfo? CaptureFocusedElement(BBox? bounds)
    {
        if (bounds == null) return null;
        try
        {
            var focused = AutomationElement.FocusedElement;
            if (focused == null || focused.Current.IsPassword) return null;
            if (!focused.TryGetCurrentPattern(TextPattern.Pattern, out var pattern)) return null;
            var ranges = ((TextPattern)pattern).GetSelection();
            if (ranges.Length != 1) return null;
            var range = ranges[0];
            var rects = range.GetBoundingRectangles();
            if (rects.Length == 0 || rects.Any(r => !InCapture(bounds, r.X, r.Y, r.Width, r.Height)))
                return null;
            // GetBoundingRectangles 只包含可见行。端点不在可见范围内时拒绝整段。
            var visible = ((TextPattern)pattern).GetVisibleRanges();
            if (!visible.Any(v =>
                v.CompareEndpoints(System.Windows.Automation.Text.TextPatternRangeEndpoint.Start,
                    range, System.Windows.Automation.Text.TextPatternRangeEndpoint.Start) <= 0 &&
                v.CompareEndpoints(System.Windows.Automation.Text.TextPatternRangeEndpoint.End,
                    range, System.Windows.Automation.Text.TextPatternRangeEndpoint.End) >= 0))
                return null;
            var text = range.GetText(4097);
            if (string.IsNullOrWhiteSpace(text) || text.Length > 4096) return null;
            return new FocusInfo { SelectedText = text.Trim(), TextSource = "uia:selection" };
        }
        catch (Exception ex)
        {
            Console.WriteLine($"[PROBE] UIA 异常: {ex.Message}");
            return null;
        }
    }

    static OcrInfo? CaptureOcrBounded(string imagePath, CancellationToken ct)
    {
        try
        {
            var task = Task.Run(() => RunOcr(imagePath), ct);
            if (task.Wait(TimeSpan.FromMilliseconds(OCR_TIMEOUT_MS), ct) && task.Result != null)
            {
                return task.Result;
            }
            Console.WriteLine($"[PROBE] OCR 超时放弃");
            return new OcrInfo { Text = null, Source = "ocr:timeout", Engine = "ocr_timeout", Confidence = null, LowQuality = true, Quality = "timeout" };
        }
        catch (Exception ex)
        {
            Console.WriteLine($"[PROBE] OCR 异常: {ex.Message}");
            return new OcrInfo { Text = null, Source = "ocr:error", Engine = "ocr_error", Confidence = null, LowQuality = true, Quality = "error" };
        }
    }

    static OcrInfo? RunOcr(string imagePath)
    {
        var sw = Stopwatch.StartNew();
        var engine = OcrEngine.TryCreateFromUserProfileLanguages();
        if (engine == null)
        {
            Console.WriteLine("[PROBE] Windows.Media.Ocr 引擎不可用（无匹配语言）");
            return new OcrInfo { Text = null, Source = "ocr:unavailable", Engine = "ocr_unavailable", Confidence = null, LowQuality = true, Quality = "unavailable" };
        }

        var original = LoadSoftwareBitmap(imagePath);
        if (original == null) return new OcrInfo { Text = null, Source = "ocr:error", Engine = "ocr_error", Confidence = null, LowQuality = true, Quality = "decode_error" };

        bool small = original.PixelWidth < 150 || original.PixelHeight < 50;
        int scale = small ? (original.PixelWidth < 60 ? 4 : 3) : 1;
        string method = small ? $"upscale{scale}x" : "direct";

        // 收集多次 pass：小图 = [原图直识(放大前), 放大后, 放大+灰度]；大图 = [原图直识, 灰度]
        var passes = new List<(string text, float conf)>();
        passes.Add(Recognize(engine, original));                       // pass0: 放大前(原图直识)
        if (small)
        {
            passes.Add(Recognize(engine, UpscaleBmp(original, scale)));              // pass1: 放大后
            passes.Add(Recognize(engine, UpscaleBmp(GrayscaleBmp(original), scale))); // pass2: 放大+灰度
        }
        else
        {
            passes.Add(Recognize(engine, GrayscaleBmp(original)));      // pass1: 灰度变体
        }

        sw.Stop();
        Console.WriteLine($"[PROBE][ocr] passes=[{string.Join(" | ", passes.Select(p => $"'{Esc(p.text)}'"))}] 识别耗时={sw.ElapsedMilliseconds}ms");
        // 关键：Windows.Media.Ocr 对 CJK 每字以空格拆分，故不能用空格判乱码；
        // 采用"去空格后的跨 pass 最长连续一致片段"作为可证伪判据（稳定性 + 成词特征）。

        // ── 可证伪判据：去空格后，多次 pass 两两的最长连续一致片段 ──
        var norms = passes.Select(p => Strip(p.text)).ToArray();
        int agreeMax = 0;
        for (int i = 0; i < norms.Length; i++)
            for (int j = i + 1; j < norms.Length; j++)
                agreeMax = Math.Max(agreeMax, LongestCommonRun(norms[i], norms[j]));
        int lenMax = norms.Max(x => x.Length);
        string finalText = norms.OrderByDescending(x => x.Length).First();
        // 孤立字符惩罚：对"原始(未去空格)文本"做连续成词散列检测。
        // Windows.Media.Ocr 对中文单字自加空格（如 "态 后 拖 卩 刊"），若所有 token 均为单字散列
        // → 零成词信息，即便跨 pass 高度一致(agree 高)也是稳定乱码，必须判不可用并走 Paddle 兜底。
        var eval = Evaluate(passes.OrderByDescending(p => Strip(p.text).Length).First().text);
        bool lowQuality = lenMax < 2 || agreeMax < 2 || eval.Bad;
        string engineUsed = "windows_media_ocr";

        // ── 若判不可用 → PaddleOCR 兜底（独立引擎共识；本地探测 + 有界）──
        if (lowQuality)
        {
            var p = TryPaddleOcr(imagePath);
            if (!string.IsNullOrEmpty(p))
            {
                string pc = Strip(p);
                if (LargeRun(pc) >= 2) { finalText = pc; lowQuality = false; engineUsed = "paddle_ocr"; method = "paddle"; }
            }
        }

        if (lowQuality)
            Console.WriteLine($"[PROBE][ocr] 判定低质/不可用 agree={agreeMax} lenMax={lenMax} 引擎={engineUsed}");

        return new OcrInfo
        {
            Text = string.IsNullOrEmpty(finalText) ? null : finalText,
            Source = engineUsed == "paddle_ocr" ? "ocr:paddle" : "ocr:win",
            Engine = engineUsed,
            Confidence = Math.Round(passes.Max(p => p.conf), 3),
            Upscaled = small,
            LowQuality = lowQuality,
            Quality = $"agree={agreeMax},lenMax={lenMax},scatter={eval.Scattered},maxRun={eval.MaxRun},method={method},pre={Esc(passes[0].text)}",
            BeforeUpscale = string.IsNullOrEmpty(passes[0].text) ? null : Strip(passes[0].text),
            AfterUpscale = small && passes.Count > 1 ? (string.IsNullOrEmpty(passes[1].text) ? null : Strip(passes[1].text)) : null
        };
    }

    // 去空白
    static string Strip(string s)
    {
        if (string.IsNullOrEmpty(s)) return "";
        var sb = new StringBuilder(s.Length);
        foreach (char c in s) if (!char.IsWhiteSpace(c)) sb.Append(c);
        return sb.ToString();
    }

    // 最长连续一致子串长度（去空格后的文本，两两 pass 稳定片段）
    static int LongestCommonRun(string a, string b)
    {
        if (a.Length == 0 || b.Length == 0) return 0;
        int best = 0;
        var dp = new int[a.Length, b.Length];
        for (int i = 0; i < a.Length; i++)
            for (int j = 0; j < b.Length; j++)
            {
                if (a[i] == b[j])
                {
                    dp[i, j] = (i > 0 && j > 0) ? dp[i - 1, j - 1] + 1 : 1;
                    if (dp[i, j] > best) best = dp[i, j];
                }
            }
        return best;
    }

    // 单个 pass 内：最长连续非空白 run（成词特征）——用于 Paddle 兜底判据
    static int LargeRun(string s)
    {
        int best = 0, cur = 0;
        foreach (char c in s)
        {
            if (char.IsWhiteSpace(c)) { cur = 0; }
            else { cur++; if (cur > best) best = cur; }
        }
        return best;
    }

    // (text, avgConfidence)
    static (string, float) Recognize(OcrEngine engine, SoftwareBitmap bmp)
    {
        var bgra = SoftwareBitmap.Convert(bmp, BitmapPixelFormat.Bgra8, BitmapAlphaMode.Premultiplied);
        var result = engine.RecognizeAsync(bgra).AsTask().Result;
        string text = result.Text ?? "";
        double conf = 0; int n = 0;
        var confProp = typeof(OcrWord).GetProperty("Confidence");
        foreach (var l in result.Lines)
            foreach (var w in l.Words)
            { var v = confProp?.GetValue(w); if (v is float f) { conf += f; n++; } }
        return (text, n > 0 ? (float)(conf / n) : 1.0f);
    }

    static SoftwareBitmap? LoadSoftwareBitmap(string imagePath)
    {
        try
        {
            byte[] bytes = File.ReadAllBytes(imagePath);
            var stream = new InMemoryRandomAccessStream();
            var writer = new DataWriter(stream);
            writer.WriteBytes(bytes);
            writer.StoreAsync().AsTask().Wait();
            writer.FlushAsync().AsTask().Wait();
            stream.Seek(0);
            var decoder = BitmapDecoder.CreateAsync(stream).AsTask().Result;
            return decoder.GetSoftwareBitmapAsync().AsTask().Result;
        }
        catch (Exception ex) { Console.WriteLine($"[PROBE] 图片解码失败: {ex.Message}"); return null; }
    }

    // 用 System.Drawing 高保真放大到 scale 倍，再转回 SoftwareBitmap
    static SoftwareBitmap UpscaleBmp(SoftwareBitmap src, int scale)
    {
        var srcBytes = SoftwareBitmapToPng(src);
        using var ms = new MemoryStream(srcBytes);
        using var orig = new System.Drawing.Bitmap(ms);
        int nw = orig.Width * scale, nh = orig.Height * scale;
        using var scaled = new System.Drawing.Bitmap(nw, nh);
        using (var g = System.Drawing.Graphics.FromImage(scaled))
        {
            g.InterpolationMode = System.Drawing.Drawing2D.InterpolationMode.HighQualityBicubic;
            g.DrawImage(orig, 0, 0, nw, nh);
        }
        return BitmapToSoftwareBitmap(scaled);
    }

    // 灰度化（三通道同值，避免格式问题），保持同尺寸
    static SoftwareBitmap GrayscaleBmp(SoftwareBitmap src)
    {
        var srcBytes = SoftwareBitmapToPng(src);
        using var ms = new MemoryStream(srcBytes);
        using var orig = new System.Drawing.Bitmap(ms);
        using var gray = new System.Drawing.Bitmap(orig.Width, orig.Height);
        for (int y = 0; y < orig.Height; y++)
            for (int x = 0; x < orig.Width; x++)
            {
                var px = orig.GetPixel(x, y);
                int luma = (int)(px.R * 0.299 + px.G * 0.587 + px.B * 0.114);
                gray.SetPixel(x, y, System.Drawing.Color.FromArgb(luma, luma, luma));
            }
        return BitmapToSoftwareBitmap(gray);
    }

    static SoftwareBitmap BitmapToSoftwareBitmap(System.Drawing.Bitmap bmp)
    {
        using var outMs = new MemoryStream();
        bmp.Save(outMs, System.Drawing.Imaging.ImageFormat.Png);
        var bytes = outMs.ToArray();
        var stream = new InMemoryRandomAccessStream();
        var w2 = new DataWriter(stream);
        w2.WriteBytes(bytes); w2.StoreAsync().AsTask().Wait(); w2.FlushAsync().AsTask().Wait();
        stream.Seek(0);
        var decoder = BitmapDecoder.CreateAsync(stream).AsTask().Result;
        return decoder.GetSoftwareBitmapAsync().AsTask().Result;
    }

    static byte[] SoftwareBitmapToPng(SoftwareBitmap bmp)
    {
        var stream = new InMemoryRandomAccessStream();
        var enc = BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, stream).AsTask().Result;
        enc.SetSoftwareBitmap(bmp);
        enc.FlushAsync().AsTask().Wait();
        return StreamToBytes(stream.GetInputStreamAt(0).AsStreamForRead());
    }

    // ── 可证伪判据：连续成词 vs 单字散列 ──
    // 乱码特征：汉字被空格逐字打散（如 "态 后 残 研 ）"），无任何 ≥2 字的连续片段。
    // 成词/成句特征：存在 ≥2 字符的连续 token（如 "知识图谱"）。
    static OcrEval Evaluate(string text)
    {
        if (string.IsNullOrWhiteSpace(text)) return new OcrEval { Scattered = false, MaxRun = 0, VisibleLen = 0, Bad = true };
        var tokens = text.Split((char[]?)null, StringSplitOptions.RemoveEmptyEntries);
        int maxRun = 0, vis = 0;
        foreach (var t in tokens) { int l = t.Length; vis += l; if (l > maxRun) maxRun = l; }
        bool scattered = tokens.Length >= 2 && maxRun <= 1; // ≥2 个 token 且全部是单字 → 散列
        bool bad = scattered || vis <= 1;                    // 允许判不可用：散列或过短
        return new OcrEval { Scattered = scattered, MaxRun = maxRun, VisibleLen = vis, Bad = bad };
    }

    static string PickBest(string a, string b)
    {
        var ea = Evaluate(a); var eb = Evaluate(b);
        if (ea.Bad != eb.Bad) return ea.Bad ? b : a;
        return eb.VisibleLen > ea.VisibleLen ? b : a;
    }

    static string? Esc(string? s) => s?.Replace("\n", "\\n");

    // ── 自检：可证伪判据（两个方向都要有，缺一不通过）──
    static void RunSelfTest()
    {
        Console.WriteLine("[SELFTEST] 可证伪判据自检（散列乱码→不可用；成词→有效）");
        var cases = new (string text, bool expectBad)[]
        {
            ("态 后 残 研 ）", true),      // 已知乱码（单字散列）
            ("命 态 后 拖 选 框 架 ]", true), // 已知乱码
            ("", true),                      // 空
            ("研", true),                    // 孤立单字，信息不足
            ("知识图谱的数据结构", false),   // 成词
            ("注意力机制原理", false),       // 成词
            ("Hello world", false),          // 英文成词
        };
        bool allOk = true;
        var box = new BBox { X = -50, Y = 10, W = 100, H = 40 };
        foreach (var (label, pass) in new[] {
            ("圈内选区", InCapture(box, -40, 10, 80, 20)),
            ("异地选区", !InCapture(box, 140, 10, 20, 20)),
            ("跨出圈外", !InCapture(box, 40, 10, 20, 20)),
            ("空选区", !InCapture(box, 0, 20, 0, 10)),
            ("缺少位置", !InCapture(null, 0, 20, 10, 10))
        }) {
            allOk &= pass;
            Console.WriteLine($"  {(pass ? "PASS" : "FAIL")} {label}");
        }
        foreach (var (s, expect) in cases)
        {
            var e = Evaluate(s);
            bool pass = e.Bad == expect;
            if (!pass) allOk = false;
            Console.WriteLine($"  {(pass ? "PASS" : "FAIL")} text='{s}' low_quality={e.Bad} (expect {expect}) scatter={e.Scattered} maxRun={e.MaxRun} vis={e.VisibleLen}");
        }
        // 本地认字门控（B3）：五个分支都要有判据；「关」必须压过「UIA 有文本」。
        Console.WriteLine("[SELFTEST] 本地认字门控 OcrGate");
        var gates = new (bool en, bool uia, bool img, string expect)[]
        {
            (false, true,  true,  "off"),     // 关了 + UIA 有文本 → 仍是 off
            (false, false, true,  "off"),     // 关了 + 有图 → 仍是 off（真的不跑 OCR）
            (true,  true,  true,  "uia"),     // 开了 + UIA 有文本 → 不重复 OCR
            (true,  false, true,  "ocr"),     // 开了 + 无 UIA + 有图 → 跑 OCR
            (true,  false, false, "noimage"), // 开了 + 无图 → 不跑
        };
        bool gateOk = true;
        foreach (var (en, uia, img, expect) in gates)
        {
            var got = OcrGate(en, uia, img);
            bool pass = got == expect;
            if (!pass) gateOk = false;
            Console.WriteLine($"  {(pass ? "PASS" : "FAIL")} ocr_enabled={en} uia={uia} img={img} gate={got} (expect {expect})");
        }
        Console.WriteLine(gateOk ? "[SELFTEST] ocr_gate PASS" : "[SELFTEST] ocr_gate FAIL");
        allOk = allOk && gateOk;
        Console.WriteLine(allOk ? "[SELFTEST] 全部通过" : "[SELFTEST] 存在失败");
    }

    static byte[] StreamToBytes(System.IO.Stream s)
    {
        using var ms = new MemoryStream();
        s.CopyTo(ms); return ms.ToArray();
    }

    // ── PaddleOCR 兜底：本机探测 + 有界调用（本地不联网）；无环境则标注不可用 ──
    // ⚠ 必须**懒加载**：`static readonly bool X = F()` 是类型初始化器，探针进程一启动就会
    //   spawn 一个 `python -c "import paddleocr"`（3s 超时）。本地认字关掉时连这个进程都不该起
    //   —— 否则「开关关了什么都不跑」这句话就是假的。
    static bool? _paddle;
    static bool PaddleDetected => _paddle ??= ProbePaddle();
    static bool ProbePaddle()
    {
        try
        {
            var psi = new System.Diagnostics.ProcessStartInfo("python", "-c \"import paddleocr\"")
            { RedirectStandardOutput = true, RedirectStandardError = true, WindowStyle = System.Diagnostics.ProcessWindowStyle.Hidden };
            using var p = System.Diagnostics.Process.Start(psi);
            if (p == null) return false;
            return p.WaitForExit(3000) && p.ExitCode == 0;
        }
        catch { return false; }
    }
    static string? TryPaddleOcr(string imagePath)
    {
        if (!PaddleDetected) return null;
        try
        {
            var psi = new System.Diagnostics.ProcessStartInfo("python", $"-c \"import json,sys;from paddleocr import PaddleOCR;o=PaddleOCR(use_angle_cls=True,lang='ch',show_log=False);r=o.ocr(r'{imagePath}',cls=True);print('\\n'.join(l[1][0] for l in r[0]))\"")
            { RedirectStandardOutput = true, RedirectStandardError = true, WindowStyle = System.Diagnostics.ProcessWindowStyle.Hidden };
            using var p = System.Diagnostics.Process.Start(psi);
            if (p == null) return null;
            if (!p.WaitForExit(OCR_TIMEOUT_MS)) return null;
            var text = p.StandardOutput.ReadToEnd().Trim();
            return string.IsNullOrWhiteSpace(text) ? null : text;
        }
        catch { return null; }
    }

    // ---- helpers ----
    static string? TryStr(Func<string> f) { try { var v = f(); return string.IsNullOrWhiteSpace(v) ? null : v; } catch { return null; } }

}

public struct OcrEval { public bool Scattered; public int MaxRun; public int VisibleLen; public bool Bad; }

public class ProbeRequest
{
    public BBox? Bbox { get; set; }
    public string? ImagePath { get; set; }
    // 本地认字开关（圈选改造 B3）。缺省 = false：老版本 Rust 端不带该字段时不得自行 OCR。
    public bool OcrEnabled { get; set; }
    public int? TestDelayMs { get; set; } // 可控测试延迟开关：模拟服务端忙
}
public class BBox { public int X { get; set; } public int Y { get; set; } public int W { get; set; } public int H { get; set; } }
public class ContextPacket
{
    public BBox? Bbox { get; set; }
    public FocusInfo? Focus { get; set; }
    public OcrInfo? Ocr { get; set; }
    public long? Ts { get; set; }
    public long? ProbeMs { get; set; }
    public string? Error { get; set; }
}
public class FocusInfo { public string? Name { get; set; } public string? AutomationId { get; set; } public string? ControlType { get; set; } public string? ClassName { get; set; } public string? SelectedText { get; set; } public string? TextSource { get; set; } }
public class OcrInfo
{
    public string? Text { get; set; }
    public string? Source { get; set; }        // 文本实际来源："uia:selection/value/text/legacy" 或 "ocr:win"/"ocr:paddle"/"ocr:*err"
    public string? Engine { get; set; }
    public double? Confidence { get; set; }
    public bool? Upscaled { get; set; }
    public bool? LowQuality { get; set; }
    public string? Quality { get; set; }
    public string? BeforeUpscale { get; set; } // 同一张图：放大前原图 OCR 文本（留证）
    public string? AfterUpscale { get; set; }  // 同一张图：放大后 OCR 文本（留证）
}
