import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { X } from "lucide-react";

interface PopupPayload {
  accountId: string;
  accountEmail: string;
  accountName: string;
  newMessages: number;
  latestMessageId?: number | null;
  latestFrom: string | null;
  latestFromAddr: string | null;
  latestSubject: string | null;
}

type BrandKind =
  | "netease"
  | "qq"
  | "aliyun"
  | "gmail"
  | "outlook"
  | "fallback";

function detectBrand(emailAddr?: string | null): BrandKind {
  const addr = (emailAddr ?? "").trim().toLowerCase();
  const domain = addr.includes("@") ? addr.split("@").pop() ?? "" : "";
  if (
    domain === "163.com" ||
    domain === "126.com" ||
    domain === "yeah.net" ||
    domain.endsWith(".netease.com") ||
    domain === "netease.com"
  ) {
    return "netease";
  }
  if (
    domain === "qq.com" ||
    domain === "foxmail.com" ||
    domain === "vip.qq.com" ||
    domain === "exmail.qq.com"
  ) {
    return "qq";
  }
  if (
    domain === "aliyun.com" ||
    domain === "alibaba-inc.com" ||
    domain.endsWith(".aliyun.com")
  ) {
    return "aliyun";
  }
  if (domain === "gmail.com" || domain === "googlemail.com") {
    return "gmail";
  }
  if (
    domain === "outlook.com" ||
    domain === "hotmail.com" ||
    domain === "live.com" ||
    domain === "msn.com"
  ) {
    return "outlook";
  }
  return "fallback";
}

function getEmailInitial(addr?: string | null, name?: string | null): string {
  const source = (addr || name || "").trim();
  if (!source) return "M";
  return source.charAt(0).toUpperCase();
}

function BrandLogo({
  fromAddr,
  fromName,
}: {
  fromAddr?: string | null;
  fromName?: string | null;
}) {
  const brand = detectBrand(fromAddr);

  if (brand === "netease") {
    // 网易邮箱标志（红圆 + 白色竖纹）
    return (
      <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-[#e61f26]">
        <svg viewBox="0 0 36 36" className="h-6 w-6" fill="none">
          <path
            d="M8.5 23.5L10.3 14.5M12.8 25L15.1 11.5M17.6 25L19.9 11.5M22.4 23.5L24.2 14.5M26.8 22L27.9 16"
            stroke="#ffffff"
            strokeWidth="2.4"
            strokeLinecap="round"
          />
        </svg>
      </div>
    );
  }

  if (brand === "qq") {
    // QQ 邮箱标志（经典蓝圆 + 白色信封）
    return (
      <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-[#1677ff]">
        <svg viewBox="0 0 24 24" className="h-5 w-5" fill="none">
          <rect
            x="3.5"
            y="6"
            width="17"
            height="12"
            rx="2"
            stroke="#ffffff"
            strokeWidth="1.9"
          />
          <path
            d="M4.5 7.2L12 13L19.5 7.2"
            stroke="#ffffff"
            strokeWidth="1.9"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
        </svg>
      </div>
    );
  }

  if (brand === "aliyun") {
    // 阿里邮箱标志（阿里橙圆 + 简约云括号）
    return (
      <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-[#ff6a00]">
        <svg viewBox="0 0 24 24" className="h-5 w-5" fill="none">
          <path
            d="M7.5 8.5H6C4.9 8.5 4 9.4 4 10.5V13.5C4 14.6 4.9 15.5 6 15.5H7.5M16.5 8.5H18C19.1 8.5 20 9.4 20 10.5V13.5C20 14.6 19.1 15.5 18 15.5H16.5M9.5 12H14.5"
            stroke="#ffffff"
            strokeWidth="2.1"
            strokeLinecap="round"
          />
        </svg>
      </div>
    );
  }

  if (brand === "gmail") {
    // Gmail 标志（白底浅灰圈 + 经典四色 M）
    return (
      <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full border border-slate-200 bg-white">
        <svg viewBox="0 0 24 24" className="h-5 w-5" fill="none">
          <path
            d="M4 17.5V7.5L12 13.5L20 7.5V17.5"
            stroke="#ea4335"
            strokeWidth="2.3"
            strokeLinecap="round"
            strokeLinejoin="round"
          />
          <path
            d="M4 17.5V10.5"
            stroke="#4285f4"
            strokeWidth="2.3"
            strokeLinecap="round"
          />
          <path
            d="M20 17.5V10.5"
            stroke="#34a853"
            strokeWidth="2.3"
            strokeLinecap="round"
          />
        </svg>
      </div>
    );
  }

  if (brand === "outlook") {
    // Outlook 标志（微软蓝圆 + 白色 O）
    return (
      <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-[#0078d4] text-sm font-bold text-white">
        O
      </div>
    );
  }

  // 未匹配已知品牌：取发件人邮箱首字母
  return (
    <div className="flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-slate-100 text-sm font-semibold text-slate-700 ring-1 ring-slate-200/80">
      {getEmailInitial(fromAddr, fromName)}
    </div>
  );
}

export default function NotifyPopup() {
  const [data, setData] = useState<PopupPayload | null>(null);
  const timerRef = useRef<number | null>(null);
  const hoveredRef = useRef(false);

  const dismissNow = () => {
    hoveredRef.current = false;
    if (timerRef.current) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    void invoke("dismiss_popup").catch(() => {
      void getCurrentWindow().hide().catch(() => {});
    });
  };

  const scheduleDismiss = () => {
    if (timerRef.current) window.clearTimeout(timerRef.current);
    timerRef.current = window.setTimeout(() => {
      if (!hoveredRef.current) {
        dismissNow();
      }
    }, 7000);
  };

  useEffect(() => {
    void invoke<PopupPayload | null>("get_latest_popup").then((payload) => {
      if (payload) {
        hoveredRef.current = false;
        setData(payload);
        scheduleDismiss();
      }
    });

    let unlisten: (() => void) | null = null;
    void listen<PopupPayload>("popup-mail-alert", (event) => {
      hoveredRef.current = false;
      setData(event.payload);
      scheduleDismiss();
    }).then((fn) => {
      unlisten = fn;
    });

    return () => {
      unlisten?.();
      if (timerRef.current) window.clearTimeout(timerRef.current);
    };
  }, []);

  const handleOpenMain = () => {
    hoveredRef.current = false;
    if (timerRef.current) {
      window.clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    void invoke("open_main_from_popup", {
      messageId: data?.latestMessageId ?? null,
      accountId: data?.accountId ?? null,
    });
  };

  const handleDismissPointerDown = (e: React.PointerEvent) => {
    e.stopPropagation();
    e.preventDefault();
    dismissNow();
  };

  const handleDismissClick = (e: React.MouseEvent) => {
    e.stopPropagation();
    e.preventDefault();
    dismissNow();
  };

  const sender = data?.latestFrom || data?.latestFromAddr || "新邮件";
  const subject =
    data?.latestSubject || `您有 ${data?.newMessages ?? 1} 封未读邮件`;
  const accountLabel = data?.accountName || data?.accountEmail || "聚邮";

  return (
    <div
      onMouseEnter={() => {
        hoveredRef.current = true;
      }}
      onMouseLeave={() => {
        hoveredRef.current = false;
        scheduleDismiss();
      }}
      onPointerDown={(e) => {
        if (e.button === 0) {
          handleOpenMain();
        }
      }}
      onClick={handleOpenMain}
      className="flex h-screen w-screen cursor-pointer flex-col justify-between bg-white px-4 py-3 text-slate-900 transition hover:bg-slate-50/80 select-none"
    >
      {/* 顶部：接收邮箱名称 + 右上角极简关闭 */}
      <div className="flex items-center justify-between gap-2">
        <span className="truncate text-[13.5px] font-normal text-slate-700">
          {accountLabel}
        </span>
        <button
          type="button"
          onPointerDown={handleDismissPointerDown}
          onClick={handleDismissClick}
          aria-label="关闭通知"
          title="关闭通知"
          className="flex h-7 w-7 -mr-1.5 -mt-1 shrink-0 cursor-pointer items-center justify-center rounded-md text-slate-400 transition hover:bg-slate-200/80 hover:text-slate-700"
        >
          <X className="h-4 w-4" />
        </button>
      </div>

      {/* 下方：左侧发件人品牌 Logo（或首字母）+ 右侧发件人与主题 */}
      <div className="flex items-center gap-3 pb-0.5">
        <BrandLogo
          fromAddr={data?.latestFromAddr}
          fromName={data?.latestFrom}
        />
        <div className="min-w-0 flex-1 space-y-0.5">
          <div className="flex items-center justify-between gap-2">
            <span className="truncate text-[14px] font-semibold text-slate-900">
              {sender}
            </span>
            {data && data.newMessages > 1 && (
              <span className="shrink-0 text-[11px] text-slate-400">
                共 {data.newMessages} 封
              </span>
            )}
          </div>
          <p className="truncate text-[13px] text-slate-600">{subject}</p>
        </div>
      </div>
    </div>
  );
}
