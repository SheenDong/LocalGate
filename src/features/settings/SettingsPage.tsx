import { useEffect, useState } from "react";
import { RefreshCw, RotateCw } from "lucide-react";
import { PageHeader } from "../../components/PageHeader";
import { commands } from "../../lib/commands";
import type { SettingsSnapshot } from "../../lib/contracts";

function errorText(reason: unknown) {
  return reason instanceof Error ? reason.message : String(reason);
}

function StatusLabel({ running }: { running: boolean }) {
  return <span className={`status-chip${running ? "" : " is-stopped"}`} role="status"><i aria-hidden="true" /><span>{running ? "正在运行" : "已停止"}</span></span>;
}

interface SettingsPageProps {
  onRouterRunningChange?: (running: boolean) => void;
}

export function SettingsPage({ onRouterRunningChange }: SettingsPageProps = {}) {
  const [settings, setSettings] = useState<SettingsSnapshot | null>(null);
  const [busy, setBusy] = useState<"router" | "login" | null>(null);
  const [error, setError] = useState("");

  async function loadSettings() {
    try {
      const nextSettings = await commands.getSettings();
      setSettings(nextSettings);
      onRouterRunningChange?.(nextSettings.routerRunning);
      setError("");
    } catch (reason) {
      setError(errorText(reason));
    }
  }

  useEffect(() => { void loadSettings(); }, []);

  async function toggleRouter() {
    if (!settings) return;
    setBusy("router");
    setError("");
    try {
      const nextSettings = await commands.setRouterRunning(!settings.routerRunning);
      setSettings(nextSettings);
      onRouterRunningChange?.(nextSettings.routerRunning);
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setBusy(null);
    }
  }

  async function toggleLoginStart() {
    if (!settings) return;
    const enabled = !settings.loginStart;
    setBusy("login");
    setError("");
    try {
      await commands.setLoginStart(enabled);
      setSettings({ ...settings, loginStart: enabled });
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setBusy(null);
    }
  }

  return (
    <div className="settings-page">
      <PageHeader actions={<button aria-label="刷新设置" className="icon-button" onClick={() => void loadSettings()} type="button"><RefreshCw aria-hidden="true" size={17} /></button>} title="设置" />
      {error && <p className="form-error settings-error" role="alert">{error}</p>}
      <div className="settings-grid">
        <section aria-label="网络与进程" className="settings-tray">
          <p className="eyebrow">网络与进程</p>
          <div className="setting-row">
            <div>
              <h3>Router 监听</h3>
              <p>仅绑定本机回环地址，供已接入的客户端调用。</p>
            </div>
            <div className="address-stack">
              <code>OpenAI · {settings?.openaiAddr ?? "127.0.0.1:8317"}</code>
              <code>Anthropic · {settings?.anthropicAddr ?? "127.0.0.1:8318"}</code>
            </div>
          </div>
          <div className="setting-row">
            <div>
              <h3>Router 状态</h3>
              <p>{settings?.routerRunning ? "本地双协议监听均已启动。" : "Router 已停止，启动后可接管客户端请求。"}</p>
            </div>
            <div className="setting-actions">
              {settings ? <StatusLabel running={settings.routerRunning} /> : <span className="settings-muted">正在读取</span>}
              <button className="button-secondary" disabled={busy !== null} onClick={() => void toggleRouter()} type="button">{settings?.routerRunning ? "停止 Router" : "启动 Router"}</button>
            </div>
          </div>
        </section>
        <section aria-label="应用行为" className="settings-tray">
          <p className="eyebrow">应用行为</p>
          <div className="setting-row">
            <div>
              <h3>登录时启动</h3>
              <p>登录 macOS 后自动启动后台 Router。</p>
            </div>
            <label className="switch">
              <input aria-label="登录时启动" checked={settings?.loginStart ?? false} disabled={!settings || busy !== null} onChange={() => void toggleLoginStart()} type="checkbox" />
              <span className="switch-track" />
              <span className="switch-text">{settings?.loginStart ? "已开启" : "未开启"}</span>
            </label>
          </div>
          <div className="setting-row">
            <div>
              <h3>后台运行</h3>
              <p>关闭窗口只隐藏界面，显式退出才会停止 Router。</p>
            </div>
            <span className="tag is-success">后台运行中</span>
          </div>
          <div className="setting-row">
            <div>
              <h3>隐私</h3>
              <p>Prompt、响应正文、工具参数和真实 Key 不写入日志。</p>
            </div>
            <button className="button-secondary" type="button"><RotateCw aria-hidden="true" size={16} />检查本地日志</button>
          </div>
        </section>
      </div>
    </div>
  );
}
