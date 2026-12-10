import { useEffect, useState } from "react";
import { FileSignature, Globe, Image, KeyRound, Loader2, Save, X } from "lucide-react";
import {
  getNetworkOAuthSettings,
  saveNetworkOAuthSettings,
  type NetworkOAuthSettings,
} from "../api/client";

interface SettingsModalProps {
  open: boolean;
  autoLoadRemoteImages: boolean;
  onChangeAutoLoadRemoteImages: (next: boolean) => void;
  mailSignature: string;
  onChangeMailSignature: (next: string) => void;
  onClose: () => void;
  onSaved: (msg: string) => void;
}

export default function SettingsModal({
  open,
  autoLoadRemoteImages,
  onChangeAutoLoadRemoteImages,
  mailSignature,
  onChangeMailSignature,
  onClose,
  onSaved,
}: SettingsModalProps) {
  const [proxyEnabled, setProxyEnabled] = useState(false);
  const [proxyUrl, setProxyUrl] = useState("http://127.0.0.1:7890");
  const [msClientId, setMsClientId] = useState("");
  const [googleClientId, setGoogleClientId] = useState("");
  const [googleClientSecret, setGoogleClientSecret] = useState("");
  const [remoteImagesDraft, setRemoteImagesDraft] = useState(autoLoadRemoteImages);
  const [signatureDraft, setSignatureDraft] = useState(mailSignature);
  const [saving, setSaving] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setErrorMsg(null);
    setRemoteImagesDraft(autoLoadRemoteImages);
    setSignatureDraft(mailSignature);
    void getNetworkOAuthSettings()
      .then((s) => {
        setProxyEnabled(s.proxy.enabled);
        setProxyUrl(s.proxy.url || "http://127.0.0.1:7890");
        setMsClientId(s.oauth.microsoftClientId);
        setGoogleClientId(s.oauth.googleClientId);
        setGoogleClientSecret(s.oauth.googleClientSecret);
      })
      .catch((err) => setErrorMsg(String(err)));
  }, [open]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !saving) onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, saving, onClose]);

  if (!open) return null;

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    setErrorMsg(null);
    setSaving(true);
    try {
      const payload: NetworkOAuthSettings = {
        proxy: {
          enabled: proxyEnabled,
          url: proxyUrl.trim(),
        },
        oauth: {
          microsoftClientId: msClientId.trim(),
          googleClientId: googleClientId.trim(),
          googleClientSecret: googleClientSecret.trim(),
        },
      };
      await saveNetworkOAuthSettings(payload);
      onChangeAutoLoadRemoteImages(remoteImagesDraft);
      onChangeMailSignature(signatureDraft);
      onSaved("代理、OAuth2、阅读隐私与邮件签名设置已保存");
      onClose();
    } catch (err) {
      setErrorMsg(String(err));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-slate-900/40 p-4 backdrop-blur-[1px]"
      role="dialog"
      aria-modal="true"
      aria-labelledby="settings-modal-title"
    >
      <form
        onSubmit={handleSave}
        className="w-full max-w-lg rounded-xl border border-slate-200 bg-white shadow-xl"
      >
        <div className="flex items-center justify-between border-b border-slate-100 px-5 py-4">
          <h2
            id="settings-modal-title"
            className="text-base font-semibold text-slate-900"
          >
            网络代理与海外邮箱 OAuth2 设置
          </h2>
          <button
            type="button"
            onClick={onClose}
            disabled={saving}
            aria-label="关闭设置"
            className="cursor-pointer rounded-md p-1.5 text-slate-500 transition hover:bg-slate-100 hover:text-slate-800"
          >
            <X className="h-4 w-4" />
          </button>
        </div>

        <div className="max-h-[70vh] space-y-5 overflow-y-auto px-5 py-4">
          {/* 阅读隐私设置 */}
          <section className="space-y-2 rounded-lg border border-slate-200 bg-slate-50/70 p-3.5">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2 text-sm font-semibold text-slate-800">
                <Image className="h-4 w-4 text-blue-600" />
                <span>默认自动显示邮件远程图片</span>
              </div>
              <label className="inline-flex cursor-pointer items-center gap-1.5 text-xs font-medium text-slate-700">
                <input
                  type="checkbox"
                  checked={remoteImagesDraft}
                  onChange={(e) => setRemoteImagesDraft(e.target.checked)}
                  className="h-4 w-4 accent-blue-600"
                />
                开启
              </label>
            </div>
            <p className="text-[11px] text-slate-500">
              关闭后将在阅读和回复引用中默认拦截外部追踪像素图片，并在需要时按单封手动点击显示。
            </p>
          </section>

          {/* 默认个人邮件签名 */}
          <section className="space-y-2 rounded-lg border border-slate-200 bg-slate-50/70 p-3.5">
            <div className="flex items-center gap-2 text-sm font-semibold text-slate-800">
              <FileSignature className="h-4 w-4 text-blue-600" />
              <span>默认邮件签名（发信时自动插入）</span>
            </div>
            <textarea
              rows={3}
              value={signatureDraft}
              onChange={(e) => setSignatureDraft(e.target.value)}
              placeholder={"例如：\n张三 | 产品经理\n电话：138-0000-0000"}
              className="w-full resize-none rounded-lg border border-slate-300 bg-white px-3 py-2 text-xs leading-relaxed text-slate-900 outline-none focus:border-blue-600"
            />
            <p className="text-[11px] text-slate-500">
              留空则不插入签名；填写后将在写新邮件、回复或转发时自动附在正文下方。
            </p>
          </section>

          {/* 本地代理配置 */}
          <section className="space-y-2.5 rounded-lg border border-slate-200 bg-slate-50/70 p-3.5">
            <div className="flex items-center justify-between">
              <div className="flex items-center gap-2 text-sm font-semibold text-slate-800">
                <Globe className="h-4 w-4 text-blue-600" />
                <span>本地网络代理（用于连接 Gmail / Outlook）</span>
              </div>
              <label className="inline-flex cursor-pointer items-center gap-1.5 text-xs font-medium text-slate-700">
                <input
                  type="checkbox"
                  checked={proxyEnabled}
                  onChange={(e) => setProxyEnabled(e.target.checked)}
                  className="h-4 w-4 accent-blue-600"
                />
                启用
              </label>
            </div>
            <div>
              <input
                type="text"
                value={proxyUrl}
                onChange={(e) => setProxyUrl(e.target.value)}
                disabled={!proxyEnabled}
                placeholder="http://127.0.0.1:7890 或 socks5://127.0.0.1:7891"
                className="w-full rounded-lg border border-slate-300 bg-white px-3 py-2 text-xs text-slate-900 outline-none focus:border-blue-600 disabled:bg-slate-100 disabled:text-slate-400"
              />
              <p className="mt-1 text-[11px] text-slate-500">
                支持本地 HTTP 与 SOCKS5 代理；若本机已开 TUN 全局透明代理可保持关闭。
              </p>
            </div>
          </section>

          {/* OAuth2 客户端配置 */}
          <section className="space-y-3 rounded-lg border border-slate-200 bg-slate-50/70 p-3.5">
            <div className="flex items-center gap-2 text-sm font-semibold text-slate-800">
              <KeyRound className="h-4 w-4 text-blue-600" />
              <span>OAuth2 客户端凭据（Outlook / Gmail 浏览器授权）</span>
            </div>

            <div>
              <label
                htmlFor="ms-client-id"
                className="block text-xs font-medium text-slate-700"
              >
                Microsoft Outlook / Hotmail Client ID（Azure 应用 ID）
              </label>
              <input
                id="ms-client-id"
                type="text"
                value={msClientId}
                onChange={(e) => setMsClientId(e.target.value)}
                placeholder="例如：xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx"
                className="mt-1 w-full rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs outline-none focus:border-blue-600"
              />
              <p className="mt-1 text-[11px] text-slate-500">
                在 Azure Portal → 应用注册中免费创建「公共客户端/桌面」，添加重定向 URI：<code>http://localhost</code>，并勾选个人 Microsoft 账户支持。
              </p>
            </div>

            <div className="border-t border-slate-200/80 pt-3">
              <label
                htmlFor="google-client-id"
                className="block text-xs font-medium text-slate-700"
              >
                Google Gmail OAuth Client ID（选填，也可用应用专用密码直连）
              </label>
              <input
                id="google-client-id"
                type="text"
                value={googleClientId}
                onChange={(e) => setGoogleClientId(e.target.value)}
                placeholder="xxx.apps.googleusercontent.com"
                className="mt-1 w-full rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs outline-none focus:border-blue-600"
              />
              <input
                type="password"
                value={googleClientSecret}
                onChange={(e) => setGoogleClientSecret(e.target.value)}
                placeholder="Google Client Secret（桌面端凭据提供时填写）"
                className="mt-2 w-full rounded-lg border border-slate-300 bg-white px-3 py-1.5 text-xs outline-none focus:border-blue-600"
              />
            </div>
          </section>

          {errorMsg && (
            <div
              role="alert"
              className="rounded-lg border border-rose-200 bg-rose-50 px-3 py-2 text-xs text-rose-700"
            >
              {errorMsg}
            </div>
          )}
        </div>

        <div className="flex items-center justify-end gap-2 border-t border-slate-100 px-5 py-3.5">
          <button
            type="button"
            onClick={onClose}
            disabled={saving}
            className="cursor-pointer rounded-lg px-3.5 py-2 text-sm font-medium text-slate-600 transition hover:bg-slate-100"
          >
            取消
          </button>
          <button
            type="submit"
            disabled={saving}
            className="inline-flex cursor-pointer items-center gap-1.5 rounded-lg bg-blue-600 px-4 py-2 text-sm font-medium text-white shadow-xs transition hover:bg-blue-700 disabled:opacity-60"
          >
            {saving ? (
              <Loader2 className="h-4 w-4 animate-spin" />
            ) : (
              <Save className="h-4 w-4" />
            )}
            保存设置
          </button>
        </div>
      </form>
    </div>
  );
}
