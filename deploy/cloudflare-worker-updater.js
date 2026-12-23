/**
 * 聚邮（Juyou）自动更新 Cloudflare Workers 反代脚本
 * 绑定自定义域名：https://ff.dyxiu.cn
 *
 * 功能说明：
 * 1. 仅白名单反代 xiaoaoke/email 仓库的 GitHub Releases 资产，防止被滥用为公网代理。
 * 2. GET /latest.json -> 反代 GitHub 最新 Release 的 latest.json（禁用强缓存，发版秒生效）。
 * 3. GET /releases/download/<tag>/<asset> -> 自动跟随 GitHub 302 跳转至 objects.githubusercontent.com，
 *    将安装包二进制流式透传给国内客户端，全程走 https://ff.dyxiu.cn 直连无需翻墙。
 */

const GITHUB_OWNER = "xiaoaoke";
const GITHUB_REPO = "email";

export default {
  async fetch(request) {
    if (request.method !== "GET" && request.method !== "HEAD") {
      return new Response("Method Not Allowed", { status: 405 });
    }

    const url = new URL(request.url);
    const pathname = url.pathname;

    // 健康检查：浏览器访问 https://ff.dyxiu.cn 确认 Worker 正常运行
    if (pathname === "/" || pathname === "/health") {
      return new Response(
        JSON.stringify({
          ok: true,
          service: "juyou-updater-proxy",
          repo: `${GITHUB_OWNER}/${GITHUB_REPO}`,
        }),
        {
          status: 200,
          headers: {
            "Content-Type": "application/json; charset=utf-8",
            "Cache-Control": "no-store",
          },
        }
      );
    }

    let upstreamUrl = null;
    let cacheControl = "public, max-age=86400";

    if (pathname === "/latest.json") {
      upstreamUrl = `https://github.com/${GITHUB_OWNER}/${GITHUB_REPO}/releases/latest/download/latest.json`;
      cacheControl = "no-cache, no-store, must-revalidate";
    } else if (/^\/releases\/download\/v[0-9]+\.[0-9]+\.[0-9]+[^/]*\/[A-Za-z0-9._-]+$/.test(pathname)) {
      upstreamUrl = `https://github.com/${GITHUB_OWNER}/${GITHUB_REPO}${pathname}`;
    } else {
      return new Response("Not Found", { status: 404 });
    }

    // 关键：redirect: "follow" 在 Worker 内部自动跟随 GitHub 302 到 objects.githubusercontent.com
    const upstreamResp = await fetch(upstreamUrl, {
      method: request.method,
      redirect: "follow",
      headers: {
        "User-Agent": "Juyou-Updater-Worker/1.0",
      },
    });

    if (!upstreamResp.ok) {
      return new Response(`Upstream error: ${upstreamResp.status}`, {
        status: upstreamResp.status,
        headers: { "Cache-Control": "no-store" },
      });
    }

    const respHeaders = new Headers();
    const contentType = upstreamResp.headers.get("Content-Type");
    const contentLength = upstreamResp.headers.get("Content-Length");
    const contentDisposition = upstreamResp.headers.get("Content-Disposition");

    if (contentType) respHeaders.set("Content-Type", contentType);
    if (contentLength) respHeaders.set("Content-Length", contentLength);
    if (contentDisposition) respHeaders.set("Content-Disposition", contentDisposition);
    respHeaders.set("Cache-Control", cacheControl);
    respHeaders.set("Access-Control-Allow-Origin", "*");

    return new Response(upstreamResp.body, {
      status: upstreamResp.status,
      headers: respHeaders,
    });
  },
};
