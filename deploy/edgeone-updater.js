/**
 * 聚邮（Juyou）自动更新 - 腾讯 EdgeOne 边缘函数（Edge Functions）反代脚本
 * 绑定域名：https://ff.dyxiu.cn
 * 站点加速区域建议选择：全球可用区（不含中国大陆）/ 香港及海外节点，确保边缘节点可稳定回源 GitHub
 */

const GITHUB_OWNER = "xiaoaoke";
const GITHUB_REPO = "email";

addEventListener("fetch", (event) => {
  event.respondWith(handleRequest(event.request));
});

async function handleRequest(request) {
  if (request.method !== "GET" && request.method !== "HEAD") {
    return new Response("Method Not Allowed", { status: 405 });
  }

  const url = new URL(request.url);
  const pathname = url.pathname;

  // 健康检查接口：访问 https://ff.dyxiu.cn 验证部署是否生效
  if (pathname === "/" || pathname === "/health") {
    return new Response(
      JSON.stringify({
        ok: true,
        service: "juyou-updater-edgeone",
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
  } else if (
    /^\/releases\/download\/v[0-9]+\.[0-9]+\.[0-9]+[^/]*\/[A-Za-z0-9._-]+$/.test(pathname)
  ) {
    upstreamUrl = `https://github.com/${GITHUB_OWNER}/${GITHUB_REPO}${pathname}`;
  } else {
    return new Response("Not Found", { status: 404 });
  }

  // 自动跟随 GitHub 302 跳转至 objects.githubusercontent.com 并流式透传安装包
  const upstreamResp = await fetch(upstreamUrl, {
    method: request.method,
    redirect: "follow",
    headers: {
      "User-Agent": "Juyou-Updater-EdgeOne/1.0",
    },
  });

  if (!upstreamResp.ok) {
    return new Response(`Upstream error: ${upstreamResp.status}`, {
      status: upstreamResp.status,
      headers: { "Cache-Control": "no-store" },
    });
  }

  const respHeaders = new Headers();
  for (const key of ["Content-Type", "Content-Length", "Content-Disposition"]) {
    const val = upstreamResp.headers.get(key);
    if (val) respHeaders.set(key, val);
  }
  respHeaders.set("Cache-Control", cacheControl);
  respHeaders.set("Access-Control-Allow-Origin", "*");

  return new Response(upstreamResp.body, {
    status: upstreamResp.status,
    headers: respHeaders,
  });
}
