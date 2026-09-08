import { useEffect, useRef, useState } from "react";
import { AlertTriangle, Eye, EyeOff, LoaderCircle, XCircle } from "lucide-react";
import type { BalanceQueryConfig, BalanceTestResult, CapabilityProbeResult, ProviderDraft, ProviderEndpointInspection, ProviderEndpointInspectionRequest, ProviderModelDraft, ProviderSaveRequest, ProviderSummary, Protocol } from "../../lib/contracts";
import { PageHeader } from "../../components/PageHeader";
import { ProviderModelDrawer, type ProviderCatalogState } from "./ProviderModelDrawer";
import { effectiveProviderAddress, protocolsInvalidatedByChange } from "./providerAddress";
import { defaultBalanceDraft, ProviderBalanceEditor } from "./ProviderBalanceEditor";

export interface ProviderEditorProps {
  onSaved?: (request: ProviderSaveRequest) => void | Promise<void>;
  onCancel?: () => void;
  onDiscover?: (protocol: Protocol, baseUrl: string, fullUrl: boolean, useSystemProxy: boolean, apiKey: string, providerId?: string) => Promise<ProviderModelDraft[]>;
  onInspect?: (request: ProviderEndpointInspectionRequest) => Promise<ProviderEndpointInspection>;
  onReadApiKey?: (providerId: string) => Promise<string | null>;
  onReadBalanceConfig?: (providerId: string) => Promise<BalanceQueryConfig | null>;
  onValidateBalance?: (providerId: string | null, providerBaseUrl: string, useSystemProxy: boolean, draft: BalanceQueryConfig, transientApiKey: string | null) => Promise<BalanceTestResult>;
  provider?: ProviderSummary;
}

type ProtocolState = "idle" | "dirty" | "validating" | "verified" | "error" | "closed";

const protocols: Protocol[] = ["OpenAi", "Anthropic"];

function labelFor(protocol: Protocol) {
  return protocol === "OpenAi" ? "OpenAI" : "Anthropic";
}

function subtitleFor(protocol: Protocol) {
  return protocol === "OpenAi" ? "实际 API 能力" : "实际 API 能力";
}

function needsSupplementalValidation(provider: ProviderSummary | undefined, protocol: Protocol) {
  return provider?.missingCapabilities.some((capability) => protocol === "OpenAi"
    ? capability === "openai_responses" || capability === "openai_chat_completions"
    : capability === "anthropic_messages") ?? false;
}

function validUrl(value: string) {
  try {
    const url = new URL(value.trim());
    return (url.protocol === "https:" || url.protocol === "http:") && Boolean(url.hostname);
  } catch {
    return false;
  }
}

function replaceProtocolModels(current: ProviderModelDraft[], discovered: ProviderModelDraft[], protocol: Protocol) {
  const seen = new Set<string>();
  const next = discovered.filter((model) => model.protocol === protocol && model.id.length > 0).filter((model) => {
    if (seen.has(model.id)) return false;
    seen.add(model.id);
    return true;
  });
  return [...current.filter((model) => model.protocol !== protocol), ...next];
}

function userFacingDiscoveryError(reason: unknown) {
  const message = reason instanceof Error ? reason.message : String(reason);
  return /[\u3400-\u9fff]/u.test(message) ? message : "校验失败，请检查 API Key 和基础地址后重试";
}

function capabilityLabel(capability: string) {
  if (capability === "openai_responses" || capability === "open_ai_responses") return "Responses API";
  if (capability === "openai_image_generation") return "OpenAI Image Generation";
  if (capability === "openai_chat_completions" || capability === "open_ai_chat_completions") return "Chat Completions API";
  if (capability === "anthropic_messages") return "Messages API";
  return "未知 API 能力";
}

function probeStatusText(status: CapabilityProbeResult["status"]) {
  if (status === "success") return "已通过";
  if (status === "authentication_failure") return "鉴权失败";
  if (status === "path_unsupported") return "路径不支持";
  if (status === "model_unavailable") return "模型不可用";
  if (status === "rate_limited") return "触发限流";
  if (status === "network_failure") return "网络失败";
  return "上游异常";
}

function failureSummary(probes: CapabilityProbeResult[]) {
  return probes.filter((probe) => probe.status !== "success").map((probe) => `${capabilityLabel(probe.capability)}：${probeStatusText(probe.status)}`).join("、");
}

export function ProviderEditor({ onSaved, onCancel, onDiscover, onInspect, onReadApiKey, onReadBalanceConfig, onValidateBalance, provider }: ProviderEditorProps) {
  const existingEndpoints = Object.fromEntries(protocols.map((protocol) => [protocol, provider?.endpoints.find((endpoint) => endpoint.protocol === protocol)])) as Record<Protocol, ProviderSummary["endpoints"][number] | undefined>;
  const [name, setName] = useState(provider?.name ?? "");
  const [websiteUrl, setWebsiteUrl] = useState(provider?.websiteUrl ?? "");
  const [baseUrl, setBaseUrl] = useState(provider?.baseUrl ?? "");
  const [fullUrl, setFullUrl] = useState(provider?.fullUrl ?? false);
  const [useSystemProxy, setUseSystemProxy] = useState(provider?.useSystemProxy ?? false);
  const [apiKey, setApiKey] = useState("");
  const [apiKeyLoading, setApiKeyLoading] = useState(Boolean(provider?.hasApiKey && onReadApiKey));
  const [showApiKey, setShowApiKey] = useState(false);
  const [urls, setUrls] = useState<Record<Protocol, string>>({
    OpenAi: existingEndpoints.OpenAi?.baseUrl ?? "",
    Anthropic: existingEndpoints.Anthropic?.baseUrl ?? "",
  });
  const [priorities, setPriorities] = useState<Record<Protocol, string>>({
    OpenAi: String(existingEndpoints.OpenAi?.priority ?? 1),
    Anthropic: String(existingEndpoints.Anthropic?.priority ?? 1),
  });
  const [enabled, setEnabled] = useState<Record<Protocol, boolean>>({
    OpenAi: Boolean(existingEndpoints.OpenAi?.enabled),
    Anthropic: Boolean(existingEndpoints.Anthropic?.enabled),
  });
  const [states, setStates] = useState<Record<Protocol, ProtocolState>>({
    OpenAi: existingEndpoints.OpenAi?.enabled ? needsSupplementalValidation(provider, "OpenAi") ? "dirty" : "verified" : existingEndpoints.OpenAi ? "closed" : "idle",
    Anthropic: existingEndpoints.Anthropic?.enabled ? needsSupplementalValidation(provider, "Anthropic") ? "dirty" : "verified" : existingEndpoints.Anthropic ? "closed" : "idle",
  });
  const [errors, setErrors] = useState<Record<Protocol, string>>({ OpenAi: "", Anthropic: "" });
  const [models, setModels] = useState<ProviderModelDraft[]>(provider?.models ?? []);
  const [validationModels, setValidationModels] = useState<Record<Protocol, string>>({
    OpenAi: provider?.validationModels.find((model) => model.protocol === "OpenAi")?.modelId
      ?? provider?.models.find((model) => model.protocol === "OpenAi")?.id
      ?? "",
    Anthropic: provider?.validationModels.find((model) => model.protocol === "Anthropic")?.modelId
      ?? provider?.models.find((model) => model.protocol === "Anthropic")?.id
      ?? "",
  });
  const [probes, setProbes] = useState<Record<Protocol, CapabilityProbeResult[]>>({ OpenAi: [], Anthropic: [] });
  const [discoveredModels, setDiscoveredModels] = useState<ProviderModelDraft[]>([]);
  const [catalogStates, setCatalogStates] = useState<Record<Protocol, ProviderCatalogState>>({ OpenAi: "idle", Anthropic: "idle" });
  const [discoveryErrors, setDiscoveryErrors] = useState<Record<Protocol, string>>({ OpenAi: "", Anthropic: "" });
  const [drawerProtocol, setDrawerProtocol] = useState<Protocol | null>(null);
  const [drawerTrigger, setDrawerTrigger] = useState<HTMLButtonElement | null>(null);
  const [formError, setFormError] = useState("");
  const [saving, setSaving] = useState(false);
  const [dirty, setDirty] = useState(!provider);
  const [balanceDraft, setBalanceDraft] = useState(() => defaultBalanceDraft(provider?.id ?? ""));
  const [balanceLoading, setBalanceLoading] = useState(Boolean(provider && onReadBalanceConfig));
  const [balanceValidating, setBalanceValidating] = useState(false);
  const validationVersions = useRef<Record<Protocol, number>>({ OpenAi: 0, Anthropic: 0 });

  useEffect(() => {
    if (!provider?.hasApiKey || !onReadApiKey) return;
    let active = true;
    setApiKeyLoading(true);
    onReadApiKey(provider.id)
      .then((savedApiKey) => {
        if (active) setApiKey(savedApiKey ?? "");
      })
      .catch((reason) => {
        if (active) setFormError(reason instanceof Error ? reason.message : String(reason));
      })
      .finally(() => {
        if (active) setApiKeyLoading(false);
      });
    return () => { active = false; };
  }, [onReadApiKey, provider?.hasApiKey, provider?.id]);

  useEffect(() => {
    if (!provider || !onReadBalanceConfig) return;
    let active = true;
    setBalanceLoading(true);
    onReadBalanceConfig(provider.id)
      .then((saved) => {
        if (active) setBalanceDraft(saved ?? defaultBalanceDraft(provider.id));
      })
      .catch((reason) => {
        if (active) setFormError(reason instanceof Error ? reason.message : String(reason));
      })
      .finally(() => {
        if (active) setBalanceLoading(false);
      });
    return () => { active = false; };
  }, [onReadBalanceConfig, provider?.id]);

  const hasApiKey = Boolean(apiKey.trim()) || Boolean(provider?.hasApiKey);
  const protocolValidating = protocols.some((protocol) => states[protocol] === "validating");
  const catalogLoading = protocols.some((protocol) => catalogStates[protocol] === "loading");
  const networkPolicyDisabledReason = saving
    ? "正在保存供应商"
    : protocolValidating
      ? "正在校验协议可用性"
      : catalogLoading
        ? "正在读取模型目录"
        : balanceValidating
          ? "正在验证余额查询"
          : apiKeyLoading || balanceLoading
            ? "正在读取供应商配置"
            : "";

  function isConfigured(protocol: Protocol) {
    return hasApiKey
      && validUrl(effectiveProviderAddress(baseUrl, urls[protocol]))
      && Number(priorities[protocol]) >= 1;
  }

  function markDirty() {
    setDirty(true);
  }

  function invalidate(protocol: Protocol) {
    validationVersions.current[protocol] += 1;
    setEnabled((current) => ({ ...current, [protocol]: false }));
    setErrors((current) => ({ ...current, [protocol]: "" }));
    setProbes((current) => ({ ...current, [protocol]: [] }));
    setStates((current) => ({
      ...current,
      [protocol]: current[protocol] === "verified" || current[protocol] === "validating" ? "dirty" : "idle",
    }));
  }

  function handleApiKeyChange(value: string) {
    setApiKey(value);
    setShowApiKey(false);
    protocols.forEach(invalidate);
    setCatalogStates({ OpenAi: "idle", Anthropic: "idle" });
    setDiscoveryErrors({ OpenAi: "", Anthropic: "" });
    markDirty();
  }

  function handleUrlChange(protocol: Protocol, value: string) {
    setUrls((current) => ({ ...current, [protocol]: value }));
    invalidate(protocol);
    setCatalogStates((current) => ({ ...current, [protocol]: "idle" }));
    setDiscoveryErrors((current) => ({ ...current, [protocol]: "" }));
    markDirty();
  }

  function invalidateAddressChange(field: "公共地址" | "完整 URL") {
    protocolsInvalidatedByChange(
      field,
      urls,
      protocols.filter((protocol) => enabled[protocol]),
    ).forEach(invalidate);
    setCatalogStates((current) => ({
      ...current,
      ...Object.fromEntries(
        (field === "完整 URL" ? protocols : protocols.filter((protocol) => !urls[protocol].trim()))
          .map((protocol) => [protocol, "idle"]),
      ),
    }));
    markDirty();
  }

  function handleBaseUrlChange(value: string) {
    setBaseUrl(value);
    invalidateAddressChange("公共地址");
  }

  function handleSystemProxyChange(value: boolean) {
    setUseSystemProxy(value);
    markDirty();
  }

  function handleFullUrlChange(value: boolean) {
    setFullUrl(value);
    invalidateAddressChange("完整 URL");
  }

  function handlePriorityChange(protocol: Protocol, value: string) {
    setPriorities((current) => ({ ...current, [protocol]: value }));
    markDirty();
  }

  function handleValidationModelChange(protocol: Protocol, value: string) {
    setValidationModels((current) => ({ ...current, [protocol]: value }));
    invalidate(protocol);
    markDirty();
  }

  async function discoverProtocolModels(protocol: Protocol) {
    const effectiveUrl = effectiveProviderAddress(baseUrl, urls[protocol]);
    if (!onDiscover || !hasApiKey || !validUrl(effectiveUrl)) return;
    setCatalogStates((current) => ({ ...current, [protocol]: "loading" }));
    setDiscoveryErrors((current) => ({ ...current, [protocol]: "" }));
    try {
      const discovered = await onDiscover(protocol, effectiveUrl, fullUrl, useSystemProxy, apiKey.trim(), provider?.id);
      setDiscoveredModels((current) => replaceProtocolModels(current, discovered, protocol));
      setCatalogStates((current) => ({ ...current, [protocol]: "success" }));
    } catch (reason) {
      const rawMessage = reason instanceof Error ? reason.message : String(reason);
      const unsupported = /HTTP\s+(404|405)\b|模型列表不可用/u.test(rawMessage);
      const message = unsupported ? "模型列表不可用" : userFacingDiscoveryError(reason);
      setDiscoveryErrors((current) => ({ ...current, [protocol]: message }));
      setCatalogStates((current) => ({ ...current, [protocol]: unsupported ? "unsupported" : "error" }));
    }
  }

  function openModelDrawer(protocol: Protocol, trigger: HTMLButtonElement) {
    setDrawerProtocol(protocol);
    setDrawerTrigger(trigger);
    if (catalogStates[protocol] === "idle" && onDiscover && hasApiKey && validUrl(effectiveProviderAddress(baseUrl, urls[protocol]))) {
      void discoverProtocolModels(protocol);
    }
  }

  function applyProtocolModels(protocol: Protocol, selected: ProviderModelDraft[]) {
    const protocolModels = selected.filter((model) => model.protocol === protocol);
    setModels((current) => replaceProtocolModels(current, protocolModels, protocol));
    setValidationModels((current) => {
      const available = new Set(protocolModels.map((model) => model.id));
      return {
        ...current,
        [protocol]: available.has(current[protocol]) ? current[protocol] : "",
      };
    });
    invalidate(protocol);
    markDirty();
  }

  async function validateAndEnable(protocol: Protocol) {
    if (!isConfigured(protocol) || states[protocol] === "validating") return;
    const version = validationVersions.current[protocol] + 1;
    validationVersions.current[protocol] = version;
    setEnabled((current) => ({ ...current, [protocol]: false }));
    setErrors((current) => ({ ...current, [protocol]: "" }));
    setStates((current) => ({ ...current, [protocol]: "validating" }));

    try {
      if (!onInspect) throw new Error("当前环境无法校验协议");
      const inspection = await onInspect({
        protocol,
        baseUrl: effectiveProviderAddress(baseUrl, urls[protocol]),
        fullUrl,
        useSystemProxy,
        apiKey: apiKey.trim() || null,
        providerId: provider?.id ?? null,
        validationModelId: validationModels[protocol].trim(),
      });
      if (validationVersions.current[protocol] !== version) return;
      const discovered = inspection.models.filter((model) => model.protocol === protocol && model.source === "discovered");
      setDiscoveredModels((current) => replaceProtocolModels(current, discovered, protocol));
      setProbes((current) => ({ ...current, [protocol]: inspection.probes }));
      setDiscoveryErrors((current) => ({ ...current, [protocol]: inspection.discoveryError ?? "" }));
      if (inspection.discoveryError) {
        const unsupported = /HTTP\s+(404|405)|模型列表不可用/u.test(inspection.discoveryError);
        setCatalogStates((current) => ({ ...current, [protocol]: unsupported ? "unsupported" : "error" }));
      } else {
        setCatalogStates((current) => ({ ...current, [protocol]: "success" }));
      }
      // 供应商接入只验证地址和密钥；模型不存在或限流不代表端点不可用。
      const endpointVerified = !inspection.discoveryError
        || inspection.probes.some((probe) => probe.status === "success" || probe.status === "model_unavailable" || probe.status === "rate_limited");
      if (!endpointVerified) {
        throw new Error(failureSummary(inspection.probes) || "没有通过实际端点验证");
      }
      setEnabled((current) => ({ ...current, [protocol]: true }));
      setStates((current) => ({ ...current, [protocol]: "verified" }));
      markDirty();
    } catch (reason) {
      if (validationVersions.current[protocol] !== version) return;
      setErrors((current) => ({ ...current, [protocol]: userFacingDiscoveryError(reason) }));
      setStates((current) => ({ ...current, [protocol]: "error" }));
    }
  }

  function closeProtocol(protocol: Protocol) {
    validationVersions.current[protocol] += 1;
    setEnabled((current) => ({ ...current, [protocol]: false }));
    setErrors((current) => ({ ...current, [protocol]: "" }));
    setProbes((current) => ({ ...current, [protocol]: [] }));
    setStates((current) => ({ ...current, [protocol]: "closed" }));
    markDirty();
  }

  function capabilityDrafts(): CapabilityProbeResult[] {
    return protocols
      .filter((protocol) => enabled[protocol])
      .flatMap((protocol) => probes[protocol]);
  }

  function endpointDrafts(): ProviderDraft["endpoints"] {
    return protocols.filter((protocol) => Boolean(existingEndpoints[protocol]) || urls[protocol].trim().length > 0 || models.some((model) => model.protocol === protocol) || enabled[protocol]).map((protocol) => ({
      protocol,
      baseUrl: urls[protocol].trim(),
      priority: Number(priorities[protocol]),
      enabled: enabled[protocol],
    }));
  }

  function validateDraft() {
    if (!name.trim()) return "请输入供应商名称";
    if (websiteUrl.trim() && !validUrl(websiteUrl)) return "请输入有效的 HTTP(S) 官网地址";
    const endpoints = endpointDrafts();
    if (endpoints.length === 0) return "至少配置一个协议端点";
    if (endpoints.some((endpoint) => !validUrl(effectiveProviderAddress(baseUrl, endpoint.baseUrl)))) return "请输入有效的 HTTP(S) API 地址";
    if (endpoints.some((endpoint) => endpoint.priority < 1)) return "优先级必须大于或等于 1";
    if (!hasApiKey) return "请输入 API Key";
    return "";
  }

  async function handleSubmit(event: React.FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (apiKeyLoading || balanceLoading) return;
    const validationError = validateDraft();
    if (validationError) {
      setFormError(validationError);
      return;
    }
    setFormError("");
    try {
      setSaving(true);
      await onSaved?.({
        draft: { name: name.trim(), websiteUrl: websiteUrl.trim(), baseUrl: baseUrl.trim(), fullUrl, useSystemProxy, endpoints: endpointDrafts(), models },
        apiKey: apiKey.trim() || null,
        validationModels: protocols.filter((protocol) => {
          const modelId = validationModels[protocol].trim();
          return Boolean(modelId) && models.some((model) => model.protocol === protocol && model.id === modelId);
        }).map((protocol) => ({ protocol, modelId: validationModels[protocol].trim() })),
        capabilityProbes: capabilityDrafts(),
        balanceDraft,
      });
    } catch (reason) {
      setFormError(reason instanceof Error ? reason.message : String(reason));
    } finally {
      setSaving(false);
    }
  }

  function catalogHint(protocol: Protocol) {
    if (catalogStates[protocol] === "loading") return { text: "正在读取模型目录", tone: "" };
    if (catalogStates[protocol] === "success") return { text: `模型目录已发现 ${discoveredModels.filter((model) => model.protocol === protocol).length} 个`, tone: "" };
    if (catalogStates[protocol] === "unsupported") return { text: "未提供模型列表，可自定义模型", tone: " is-warning" };
    if (catalogStates[protocol] === "error") return { text: "模型目录读取失败，可重试或自定义模型", tone: " is-danger" };
    return { text: "尚未读取模型目录", tone: "" };
  }

  function statusText(protocol: Protocol) {
    if (states[protocol] === "validating") return "正在校验可用性";
    if (states[protocol] === "dirty" || states[protocol] === "error") return "未验证";
    return "";
  }

  return (
    <>
    <form className="provider-editor" onSubmit={handleSubmit}>
      <PageHeader
        actions={<div className="provider-editor__head-actions">
          <span className={dirty ? "provider-draft-state is-dirty" : "provider-draft-state"}>{dirty ? "草稿 · 未保存" : "已保存"}</span>
          <button className="button-secondary" onClick={onCancel} type="button">取消</button>
          <button aria-busy={saving || undefined} className="button-primary" disabled={saving || apiKeyLoading || balanceLoading || protocols.some((protocol) => states[protocol] === "validating")} type="submit">{saving && <LoaderCircle aria-hidden="true" className="is-spinning" size={14} />}{saving ? "保存中" : provider ? "保存修改" : "保存供应商"}</button>
        </div>}
        className="provider-editor__page-head"
        summary={provider ? <span>API Key 仅保存在本机</span> : undefined}
        title={provider ? "编辑供应商" : "添加供应商"}
      />

      <section className="provider-editor__stage">
        <div className="provider-identity-grid">
          <label className="form-field"><span>供应商名称</span><input aria-label="供应商名称" onChange={(event) => { setName(event.target.value); markDirty(); }} placeholder="例如：官方 API" value={name} /></label>
          <label className="form-field"><span>官网地址</span><input aria-label="官网地址" onChange={(event) => { setWebsiteUrl(event.target.value); markDirty(); }} placeholder="https://www.example.com" type="url" value={websiteUrl} /></label>
        </div>
        <div className="provider-api-key-row">
          <div className="form-field"><span>API Key</span><div className="secret-field"><input aria-label="API Key" autoComplete="off" disabled={apiKeyLoading} onChange={(event) => handleApiKeyChange(event.target.value)} placeholder={apiKeyLoading ? "正在读取已保存 API Key" : "输入后默认隐藏"} type={showApiKey ? "text" : "password"} value={apiKey} /><button aria-label={apiKey ? showApiKey ? "隐藏 API Key" : "显示 API Key 明文" : "暂无 API Key 可查看"} className="secret-field__toggle" disabled={!apiKey || apiKeyLoading} onClick={() => setShowApiKey((current) => !current)} title={apiKey ? showApiKey ? "隐藏 API Key" : "显示 API Key 明文" : "输入 API Key 后可查看明文"} type="button">{showApiKey ? <EyeOff aria-hidden="true" size={15} /> : <Eye aria-hidden="true" size={15} />}</button></div></div>
          <label className="form-field"><span className="provider-address-label"><span>公共请求地址</span><span className="provider-full-url-toggle"><span>完整 URL</span><input aria-label="完整 URL" checked={fullUrl} className="protocol-toggle-input" onChange={(event) => handleFullUrlChange(event.target.checked)} type="checkbox" /><span aria-hidden="true" className="protocol-toggle-track" /></span></span><input aria-label="公共请求地址" onChange={(event) => handleBaseUrlChange(event.target.value)} placeholder="https://api.example.com" type="url" value={baseUrl} /></label>
        </div>

        <div className="provider-network-policy">
          <div className="provider-network-policy__copy">
            <strong>使用系统代理</strong>
            <span>该供应商的全部出站请求跟随 macOS 系统代理</span>
          </div>
          <label className="provider-network-policy__control" title={networkPolicyDisabledReason || (useSystemProxy ? "关闭系统代理" : "开启系统代理")}>
            <span>{useSystemProxy ? "已开启" : "未开启"}</span>
            <input aria-label="使用系统代理" checked={useSystemProxy} className="provider-switch-input" disabled={Boolean(networkPolicyDisabledReason)} onChange={(event) => handleSystemProxyChange(event.target.checked)} type="checkbox" />
            <span aria-hidden="true" className="provider-switch-track" />
          </label>
        </div>

        <div className="provider-endpoint-grid">
          {protocols.map((protocol) => {
            const configured = isConfigured(protocol);
            const validating = states[protocol] === "validating";
            const status = statusText(protocol);
            const label = labelFor(protocol);
            const protocolModels = models.filter((model) => model.protocol === protocol);
            const hint = catalogHint(protocol);
            return (
              <article aria-busy={validating || undefined} className={`provider-endpoint-card provider-endpoint-card--${protocol === "OpenAi" ? "openai" : "anthropic"}${enabled[protocol] ? " is-enabled" : ""}${validating ? " is-validating" : ""}`} key={protocol}>
                <span aria-hidden="true" className="provider-endpoint-card__fill" />
                <header className="provider-endpoint-card__head">
                  <div className="provider-endpoint-card__identity"><span className="provider-protocol-mark">{protocol === "OpenAi" ? "O" : "A"}</span><span><strong>{label}</strong><small>{subtitleFor(protocol)}</small></span></div>
                  <label className="protocol-toggle-label" title={validating ? "正在校验协议可用性" : enabled[protocol] ? `关闭 ${label} 协议` : configured ? `开启并校验 ${label} 协议可用性` : "请先填写 API Key、有效的 API 基础地址和优先级"}>
                    <input aria-label={`启用 ${label} 协议`} checked={enabled[protocol]} className="protocol-toggle-input" disabled={!configured || validating} onChange={(event) => event.target.checked ? void validateAndEnable(protocol) : closeProtocol(protocol)} type="checkbox" />
                    <span aria-hidden="true" className="protocol-toggle-track" />
                  </label>
                </header>

                <div className="provider-endpoint-card__form">
                  <label className="form-field"><span>协议覆盖地址</span><input aria-label={`${label} API 地址（可选）`} onChange={(event) => handleUrlChange(protocol, event.target.value)} placeholder="留空则继承公共请求地址" type="url" value={urls[protocol]} /></label>
                  <div className="provider-onboarding-summary">
                    <label className="form-field"><span>接入模型</span><output className="provider-model-value">已选择 {protocolModels.length} 个</output></label>
                    <button aria-label={`配置 ${label} 接入模型`} className="button-secondary provider-onboarding-trigger" onClick={(event) => openModelDrawer(protocol, event.currentTarget)} type="button">配置模型</button>
                  </div>
                  <p className={`provider-onboarding-hint${hint.tone}`}>{hint.text}</p>
                  <div className="provider-endpoint-card__row">
                    <label className="form-field"><span>连接验证模型（可选）</span><select aria-label={`${label} 连接验证模型`} className="provider-validation-select" onChange={(event) => handleValidationModelChange(protocol, event.target.value)} value={validationModels[protocol]}><option value="">仅校验端点</option>{protocolModels.map((model) => <option key={model.id} value={model.id}>{model.id}</option>)}</select></label>
                    <label className="form-field"><span>优先级</span><input aria-label={`${label} 优先级`} min="1" onChange={(event) => handlePriorityChange(protocol, event.target.value)} type="number" value={priorities[protocol]} /></label>
                  </div>
                  {probes[protocol].length > 0 && <ul aria-label={`${label} 能力验证结果`} className="provider-capability-list">{probes[protocol].map((probe) => <li aria-label={`${capabilityLabel(probe.capability)} ${probeStatusText(probe.status)}`} className={`is-${probe.status}`} key={probe.capability}><span>{capabilityLabel(probe.capability)}</span></li>)}</ul>}
                </div>

                {status && (
                  <div aria-live="polite" className={`provider-connection-state is-${states[protocol]}`}>
                    {states[protocol] === "validating" && <LoaderCircle aria-hidden="true" className="is-spinning" size={13} />}
                    {states[protocol] === "dirty" && <AlertTriangle aria-hidden="true" size={13} />}
                    {states[protocol] === "error" && <XCircle aria-hidden="true" size={13} />}
                    <span>{status}</span>
                    {needsSupplementalValidation(provider, protocol) && enabled[protocol] && states[protocol] === "dirty" && (
                      <button className="button-secondary" onClick={() => void validateAndEnable(protocol)} type="button">补充验证</button>
                    )}
                  </div>
                )}
              </article>
            );
          })}
        </div>
      </section>

      <ProviderBalanceEditor
        apiKey={apiKey}
        baseUrl={baseUrl}
        draft={balanceDraft}
        hasApiKey={hasApiKey}
        loading={balanceLoading}
        onChange={(nextDraft) => { setBalanceDraft(nextDraft); markDirty(); }}
        onValidate={(draft) => {
          if (!onValidateBalance) return Promise.reject(new Error("当前环境无法验证余额查询"));
          setBalanceValidating(true);
          return onValidateBalance(provider?.id ?? null, baseUrl.trim(), useSystemProxy, draft, apiKey.trim() || null)
            .finally(() => setBalanceValidating(false));
        }}
        validationContext={`${provider?.id ?? "new"}\u0000${baseUrl.trim()}\u0000${apiKey.trim() || (provider?.hasApiKey ? "saved" : "")}\u0000${useSystemProxy}`}
      />

      {formError && <p className="form-error" role="alert">{formError}</p>}
    </form>
    {drawerProtocol && <ProviderModelDrawer
      catalogError={discoveryErrors[drawerProtocol]}
      catalogState={catalogStates[drawerProtocol]}
      discovered={discoveredModels.filter((model) => model.protocol === drawerProtocol)}
      onApply={(selected) => applyProtocolModels(drawerProtocol, selected)}
      onClose={() => setDrawerProtocol(null)}
      onRefresh={() => discoverProtocolModels(drawerProtocol)}
      open
      protocol={drawerProtocol}
      selected={models.filter((model) => model.protocol === drawerProtocol)}
      trigger={drawerTrigger}
    />}
    </>
  );
}
