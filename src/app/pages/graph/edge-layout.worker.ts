import { separate, type EdgeLayout } from "./edge-layout";

self.onmessage = ({ data }: MessageEvent<EdgeLayout>) => self.postMessage(separate(data));
