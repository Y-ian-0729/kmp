// KMP 悬浮窗 Demo — 复刻 scheme-b-popup 视觉与交互
// 消息、chips、输入区均在 HTML 中静态还原；此处仅处理关闭、快捷填入与发送反馈。

function $<T extends HTMLElement>(sel: string): T | null {
  return document.querySelector(sel);
}

function bootPopup() {
  const popup = $("#popup") as HTMLElement;
  const close = $("#close") as HTMLButtonElement;
  const minimize = $("#minimize") as HTMLButtonElement;
  const input = $("#chat-input") as HTMLInputElement;
  const send = $("#send-btn") as HTMLButtonElement;
  const mic = $("#mic-btn") as HTMLButtonElement;
  const chips = document.querySelectorAll<HTMLButtonElement>(".chip");
  const messages = $("#messages") as HTMLElement;

  // 保持原有关闭按钮行为：淡出后 600ms 恢复
  close.addEventListener("click", () => {
    popup.style.opacity = "0";
    setTimeout(() => {
      popup.style.opacity = "1";
    }, 600);
  });

  // 最小化按钮同样做视觉反馈
  minimize.addEventListener("click", () => {
    popup.style.opacity = "0";
    setTimeout(() => {
      popup.style.opacity = "1";
    }, 600);
  });

  // chips 点击填入输入框
  chips.forEach((chip) => {
    chip.addEventListener("click", () => {
      input.value = chip.textContent || "";
      input.focus();
    });
  });

  // 发送按钮：仅做清空与滚动到底反馈
  send.addEventListener("click", () => {
    const text = input.value.trim();
    if (!text) return;
    input.value = "";
    messages.scrollTop = messages.scrollHeight;
  });

  // 回车发送
  input.addEventListener("keydown", (e) => {
    if (e.key === "Enter") {
      send.click();
    }
  });

  // 麦克风按钮仅做占位反馈
  mic.addEventListener("click", () => {
    input.focus();
  });
}

if (document.readyState === "loading") {
  document.addEventListener("DOMContentLoaded", bootPopup);
} else {
  bootPopup();
}
