import DOMPurify from "dompurify";

export function formatDateTime(ts: number): string {
  if (!ts) return "未知时间";
  return new Date(ts * 1000).toLocaleString("zh-CN", {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}

export function sanitizeMailHtml(
  rawHtml: string,
  allowRemoteImages: boolean
): {
  html: string;
  bodyInnerHtml: string;
  preservedStyles: string;
  blockedRemoteCount: number;
} {
  const clean = DOMPurify.sanitize(rawHtml, {
    WHOLE_DOCUMENT: true,
    ADD_TAGS: ["style"],
    ADD_ATTR: [
      "target",
      "bgcolor",
      "background",
      "align",
      "valign",
      "border",
      "cellpadding",
      "cellspacing",
    ],
    FORBID_TAGS: [
      "script",
      "iframe",
      "object",
      "embed",
      "form",
      "base",
      "meta",
      "link",
    ],
    FORBID_ATTR: [
      "onerror",
      "onload",
      "onclick",
      "onmouseover",
      "onfocus",
      "onblur",
    ],
  });

  const parser = new DOMParser();
  const doc = parser.parseFromString(clean, "text/html");
  let blockedRemoteCount = 0;

  if (!allowRemoteImages) {
    doc.querySelectorAll("img").forEach((img) => {
      const src = img.getAttribute("src") ?? "";
      if (/^https?:\/\//i.test(src.trim())) {
        blockedRemoteCount += 1;
        img.setAttribute("data-blocked-src", src);
        img.removeAttribute("src");
        img.setAttribute("alt", img.getAttribute("alt") || "[已拦截远程图片]");
        img.style.border = "1px dashed #cbd5e1";
        img.style.padding = "2px 6px";
        img.style.fontSize = "12px";
        img.style.color = "#64748b";
      }
    });
  }

  doc.querySelectorAll("a[href]").forEach((a) => {
    a.setAttribute("target", "_blank");
    a.setAttribute("rel", "noopener noreferrer");
  });

  const preservedStyles = Array.from(doc.querySelectorAll("style"))
    .map((el) => {
      const css = el.textContent ?? "";
      el.remove();
      return css.replace(/@import\s+[^;]+;/gi, "");
    })
    .filter((css) => css.trim().length > 0)
    .map((css) => `<style>${css}</style>`)
    .join("\n");

  const bodyAttrs = Array.from(doc.body.attributes)
    .map((attr) => `${attr.name}="${attr.value.replace(/"/g, "&quot;")}"`)
    .join(" ");

  const bodyInnerHtml = doc.body.innerHTML;

  const wrapped = `<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1.0" />
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data: ${
    allowRemoteImages ? "http: https:" : ""
  }; style-src 'unsafe-inline'; font-src data: ${
    allowRemoteImages ? "http: https:" : ""
  };" />
<style>
  :where(body) {
    background: #ffffff;
    color: #0f172a;
    font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", "PingFang SC", "Microsoft YaHei", sans-serif;
    font-size: 14px;
    line-height: 1.65;
    word-break: break-word;
  }
  :where(img) { max-width: 100%; height: auto; }
  :where(table) { max-width: 100%; }
  :where(pre) { white-space: pre-wrap; background: #f8fafc; padding: 12px; border-radius: 6px; }
  :where(blockquote) { margin: 8px 0; padding-left: 12px; border-left: 3px solid #cbd5e1; color: #475569; }
  :where(a) { color: #2563eb; }
</style>
${preservedStyles}
<style>
  /* 强制保证阅读器四周留白，不被邮件内联的 html/body { padding: 0 } 覆盖 */
  html {
    margin: 0 !important;
    padding: 0 !important;
    box-sizing: border-box !important;
  }
  body {
    margin: 0 !important;
    padding: 20px 28px 36px 28px !important;
    box-sizing: border-box !important;
    overflow-x: auto;
  }
</style>
</head>
<body${bodyAttrs ? ` ${bodyAttrs}` : ""}>${bodyInnerHtml}</body>
</html>`;

  return { html: wrapped, bodyInnerHtml, preservedStyles, blockedRemoteCount };
}
