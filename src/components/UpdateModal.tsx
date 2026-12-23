import { useState } from "react";
import { relaunch } from "@tauri-apps/plugin-process";
import type { Update } from "@tauri-apps/plugin-updater";
import { Download, Loader2, RefreshCw, Sparkles, X } from "lucide-react";

interface UpdateModalProps {
  update: Update | null;
  onClose: () => void;
}

function formatMB(bytes: number): string {
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export default function UpdateModal({ update, onClose }: UpdateModalProps) {
  const [downloading, setDownloading] = useState(false);
  const [downloadedBytes, setDownloadedBytes] = useState(0);
  const [totalBytes, setTotalBytes] = useState<number | null>(null);
  const [phaseText, setPhaseText] = useState<string>("");
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  if (!update) return null;

  const percent =
    totalBytes && totalBytes > 0
      ? Math.min(100, Math.round((downloadedBytes / totalBytes) * 100))
      : null;

  const handleInstallNow = async () => {
    setDownloading(true);
    setErrorMsg(null);
    setDownloadedBytes(0);
    setTotalBytes(null);
    setPhaseText("正在连接更新服务器...");

    try {
      let received = 0;
      await update.downloadAndInstall((event) => {
        if (event.event === "Started") {
          setTotalBytes(event.data.contentLength ?? null);
          setPhaseText("正在下载安装包...");
        } else if (event.event === "Progress") {
          received += event.data.chunkLength;
          setDownloadedBytes(received);
          setPhaseText("正在下载安装包...");
        } else if (event.event === "Finished") {
          setPhaseText("校验签名并安装更新，即将重启聚邮...");
        }
      });
      await relaunch();
    } catch (err) {
      setErrorMsg(`下载或安装更新失败：${String(err)}`);
      setDownloading(false);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/45 p-4 backdrop-blur-[1px]"
      role="dialog"
      aria-modal="true"
      aria-label="发现新版本"
    >
      <div className="w-full max-w-md overflow-hidden rounded-xl border border-slate-200 bg-white shadow-2xl">
        <div className="flex items-center justify-between border-b border-slate-200 px-5 py-3.5">
          <div className="flex items-center gap-2">
            <Sparkles className="h-4 w-4 text-blue-600" />
            <h2 className="text-sm font-semibold text-slate-900">
              发现聚邮新版本 v{update.version}
            </h2>
          </div>
          {!downloading && (
            <button
              type="button"
              onClick={onClose}
              aria-label="关闭"
              className="cursor-pointer rounded-md p-1 text-slate-400 transition hover:bg-slate-100 hover:text-slate-700"
            >
              <X className="h-4 w-4" />
            </button>
          )}
        </div>

        <div className="space-y-3 px-5 py-4">
          <div className="flex items-center justify-between text-xs text-slate-500">
            <span>当前版本：v{update.currentVersion}</span>
            <span className="rounded-full bg-blue-50 px-2 py-0.5 font-medium text-blue-700">
              最新：v{update.version}
            </span>
          </div>

          <div className="max-h-48 overflow-y-auto rounded-lg border border-slate-200 bg-slate-50/70 p-3 text-xs leading-relaxed whitespace-pre-wrap text-slate-700">
            {update.body?.trim() || "包含性能优化与问题修复，建议更新体验。"}
          </div>

          {downloading && (
            <div className="space-y-1.5">
              <div className="flex items-center justify-between text-xs text-slate-600">
                <span className="inline-flex items-center gap-1.5">
                  <Loader2 className="h-3.5 w-3.5 animate-spin text-blue-600" />
                  {phaseText}
                </span>
                <span className="font-mono text-[11px] text-slate-500">
                  {totalBytes
                    ? `${formatMB(downloadedBytes)} / ${formatMB(totalBytes)} (${percent ?? 0}%)`
                    : formatMB(downloadedBytes)}
                </span>
              </div>
              <div className="h-2 w-full overflow-hidden rounded-full bg-slate-100">
                <div
                  className="h-full rounded-full bg-blue-600 transition-all duration-200"
                  style={{ width: `${percent ?? 20}%` }}
                />
              </div>
            </div>
          )}

          {errorMsg && (
            <div className="rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-700">
              {errorMsg}
            </div>
          )}

          <p className="text-[11px] text-slate-400">
            安装包经 Ed25519 数字签名校验，更新后将自动保留所有邮箱账号与本地邮件数据。
          </p>
        </div>

        <div className="flex items-center justify-end gap-2 border-t border-slate-200 bg-slate-50/70 px-5 py-3">
          {!downloading && (
            <button
              type="button"
              onClick={onClose}
              className="cursor-pointer rounded-lg border border-slate-300 bg-white px-3.5 py-1.5 text-xs font-medium text-slate-700 transition hover:bg-slate-50"
            >
              稍后提醒
            </button>
          )}
          <button
            type="button"
            disabled={downloading}
            onClick={() => void handleInstallNow()}
            className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-blue-600 px-4 py-1.5 text-xs font-medium text-white transition hover:bg-blue-700 disabled:cursor-not-allowed disabled:opacity-60"
          >
            {downloading ? (
              <Loader2 className="h-3.5 w-3.5 animate-spin" />
            ) : errorMsg ? (
              <RefreshCw className="h-3.5 w-3.5" />
            ) : (
              <Download className="h-3.5 w-3.5" />
            )}
            {downloading ? "正在更新..." : errorMsg ? "重试更新" : "立即更新并重启"}
          </button>
        </div>
      </div>
    </div>
  );
}
