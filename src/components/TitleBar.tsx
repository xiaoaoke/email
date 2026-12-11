import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Copy, Minus, Square, X } from "lucide-react";
import { isTauriRuntime } from "../api/client";

export default function TitleBar() {
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    if (!isTauriRuntime()) return;
    const win = getCurrentWindow();
    const syncState = () => {
      void win.isMaximized().then(setMaximized).catch(() => {});
    };
    syncState();
    window.addEventListener("resize", syncState);
    return () => window.removeEventListener("resize", syncState);
  }, []);

  const handleMinimize = () => {
    if (!isTauriRuntime()) return;
    void getCurrentWindow().minimize();
  };

  const handleToggleMaximize = () => {
    if (!isTauriRuntime()) return;
    const win = getCurrentWindow();
    void win
      .toggleMaximize()
      .then(() => win.isMaximized().then(setMaximized))
      .catch(() => {});
  };

  const handleClose = () => {
    if (!isTauriRuntime()) return;
    // 触发 CloseRequested，由 Rust 后端自动隐藏到系统托盘驻留
    void getCurrentWindow().close();
  };

  return (
    <header className="flex h-9 shrink-0 select-none items-center justify-between border-b border-slate-200/90 bg-white">
      {/* 左侧品牌标识 + 中间整片可拖拽区域 */}
      <div
        data-tauri-drag-region
        onDoubleClick={handleToggleMaximize}
        className="flex h-full min-w-0 flex-1 items-center gap-2 pl-3.5"
      >
        <img
          src="/juyou-logo.svg"
          alt="聚邮"
          data-tauri-drag-region
          className="pointer-events-none h-5 w-5 object-contain"
        />
        <span
          data-tauri-drag-region
          className="pointer-events-none text-[13px] font-semibold tracking-tight text-slate-800"
        >
          聚邮
        </span>
      </div>

      {/* 右侧窗口控制按钮（最小化 / 最大化还原 / 隐藏到系统托盘） */}
      <div className="flex h-full shrink-0 items-center">
        <button
          type="button"
          onClick={handleMinimize}
          aria-label="最小化"
          title="最小化"
          className="flex h-full w-11 cursor-pointer items-center justify-center text-slate-500 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none"
        >
          <Minus className="h-3.5 w-3.5" />
        </button>
        <button
          type="button"
          onClick={handleToggleMaximize}
          aria-label={maximized ? "向下还原" : "最大化"}
          title={maximized ? "向下还原" : "最大化"}
          className="flex h-full w-11 cursor-pointer items-center justify-center text-slate-500 transition hover:bg-slate-100 hover:text-slate-900 focus-visible:outline-none"
        >
          {maximized ? (
            <Copy className="h-3 w-3 -scale-x-100" />
          ) : (
            <Square className="h-3 w-3" />
          )}
        </button>
        <button
          type="button"
          onClick={handleClose}
          aria-label="隐藏到系统托盘"
          title="隐藏到系统托盘"
          className="flex h-full w-11 cursor-pointer items-center justify-center text-slate-500 transition hover:bg-rose-500 hover:text-white focus-visible:outline-none"
        >
          <X className="h-4 w-4" />
        </button>
      </div>
    </header>
  );
}
