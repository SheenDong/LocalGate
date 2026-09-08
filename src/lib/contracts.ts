export type Protocol = "OpenAi" | "Anthropic";
export type ProviderLogoState = "Missing" | "Loading" | "Cached" | "Failed";
export type ApiCapability = "openai_responses" | "openai_chat_completions" | "openai_image_generation" | "anthropic_messages";
export type ProbeStatus = "success" | "network_failure" | "authentication_failure" | "path_unsupported" | "model_unavailable" | "rate_limited" | "upstream_failure";
export type ModelSource = "discovered" | "manual";

export interface CapabilityProbeResult {
  capability: ApiCapability;
  modelId: string;
  status: ProbeStatus;
  statusCode: number | null;
  latencyMs: number;
  message: string;
}

export interface ProviderEndpointInspectionRequest {
  protocol: Protocol;
  baseUrl: string;
  fullUrl: boolean;
  useSystemProxy: boolean;
  apiKey: string | null;
  providerId: string | null;
  validationModelId: string;
}

export interface ProviderEndpointInspection {
  models: ProviderModelDraft[];
  discoveryError: string | null;
  probes: CapabilityProbeResult[];
}

export interface ProviderValidationModel {
  protocol: Protocol;
  modelId: string;
}

export interface ProviderSaveRequest {
  draft: ProviderDraft;
  apiKey: string | null;
  validationModels: ProviderValidationModel[];
  capabilityProbes: CapabilityProbeResult[];
  balanceDraft: BalanceQueryConfig;
}

export interface ProviderEndpointDraft {
  protocol: Protocol;
  baseUrl: string;
  priority: number;
  enabled: boolean;
}

export interface ProviderModelDraft {
  protocol: Protocol;
  id: string;
  source: ModelSource;
}

export interface ProviderDraft {
  name: string;
  websiteUrl: string;
  baseUrl: string;
  fullUrl: boolean;
  useSystemProxy: boolean;
  endpoints: ProviderEndpointDraft[];
  models: ProviderModelDraft[];
}

export interface ProviderCapabilitySummary {
  capability: ApiCapability;
  status: ProbeStatus;
  verifiedAt: number;
}

export interface ProviderSummary {
  id: string;
  name: string;
  enabled: boolean;
  hasApiKey: boolean;
  protocols: Protocol[];
  health: "Unknown" | "Healthy" | "Degraded" | "Open" | "Disabled";
  models: ProviderModelDraft[];
  validationModels: ProviderValidationModel[];
  endpoints: ProviderEndpointDraft[];
  websiteUrl: string;
  baseUrl: string;
  fullUrl: boolean;
  useSystemProxy: boolean;
  logoState: ProviderLogoState;
  logoVersion: string | null;
  capabilityValidations: ProviderCapabilitySummary[];
  missingCapabilities: ApiCapability[];
}

export interface ProviderLogoPayload {
  mimeType: string;
  dataBase64: string;
}

export interface ProviderLogoUpdated {
  providerId: string;
  logoState: ProviderLogoState;
  logoVersion: string | null;
}

export interface OverviewSnapshot {
  routerRunning: boolean;
  routerStatus?: "running" | "stopped" | "failed";
  openaiAddr: string;
  anthropicAddr: string;
  availableEndpoints: number;
  totalEndpoints: number;
}

export interface SettingsSnapshot {
  openaiAddr: string;
  anthropicAddr: string;
  routerRunning: boolean;
  loginStart: boolean;
}

export interface RequestEventSummary {
  requestId: string;
  ingressLatencyMs?: number;
  startedAt: string;
  client: string;
  protocol: string;
  requestPath: string;
  model?: string;
  reasoningEffort?: string;
  streaming: boolean;
  providerId?: string;
  providerName?: string;
  providerEndpoint?: string;
  statusCode?: number;
  inputTokens?: number;
  outputTokens?: number;
  cacheReadTokens?: number;
  cacheWriteTokens?: number;
  reasoningTokens?: number;
  totalTokens?: number;
  firstTokenLatencyMs?: number;
  totalLatencyMs?: number;
  retryCount: number;
  failoverChain: string[];
  failureReason?: string;
  bytes: number;
}

export interface RequestLogQuery {
  client: string | null;
  providerId: string | null;
  model: string | null;
  page: number;
}

export interface RequestLogPage {
  items: RequestEventSummary[];
  totalCount: number;
  page: number;
  pageSize: number;
}

export interface RequestProviderFilterOption {
  providerId: string;
  name: string;
}

export interface RequestModelFilterOption {
  providerId: string;
  providerName: string;
  model: string;
}

export interface RequestFilterOptions {
  clients: string[];
  providers: RequestProviderFilterOption[];
  models: RequestModelFilterOption[];
}

export type RequestLifecyclePhase =
  | "request_started"
  | "route_selected"
  | "upstream_responded"
  | "request_finished"
  | "request_failed";

export interface RequestLifecycleEvent {
  sequence: number;
  occurredAt: string;
  requestId: string;
  phase: RequestLifecyclePhase;
  client?: string;
  protocol: "openai" | "anthropic";
  providerId?: string;
  model?: string;
  statusCode?: number;
  failureStage?: "ingress" | "routing" | "upstream" | "stream";
  failureReason?: string;
  ingressLatencyMs?: number;
  upstreamLatencyMs?: number;
}

export interface ActiveRequestSnapshot {
  cursor: number;
  requests: RequestLifecycleEvent[];
}

export type BalanceStatus = "unconfigured" | "disabled" | "pending" | "querying" | "success" | "failed";

export interface BalanceQueryConfig {
  providerId: string;
  queryScript: string;
  timeoutSeconds: number;
  enabled: boolean;
  intervalMinutes: number;
}

export interface BalanceTestResult {
  amount: string;
  unit: string;
  statusCode: number;
  latencyMs: number;
}

export interface BalanceState {
  providerId: string;
  version: number;
  status: BalanceStatus;
  amount: string | null;
  unit: string | null;
  queriedAt: number | null;
  error: string | null;
}

export interface ClientView {
  id: string;
  name: string;
  installed: boolean;
  managed: boolean;
  partial: boolean;
  path: string;
  protocol: string;
  error?: string;
  publishedModelCount: number;
  mappingModelCount: number;
  unavailableModelCount: number;
  configUpdatedAt: number | null;
}

export type ClientModelState = "ready" | "pending_verification" | "unavailable";

export interface ClientModelCandidate {
  exactModelId: string;
  sourceProviderCount: number;
  sourceProviderNames: string[];
  availableProviderCount: number;
  availableProviderNames: string[];
  selected: boolean;
  state: ClientModelState;
  message: string | null;
}

export interface SaveClientModelsResult {
  clientId: string;
  publishedModelIds: string[];
  failedModelIds: string[];
  configUpdatedAt: number | null;
}

export type ClaudeModelRole = "fable" | "opus" | "sonnet" | "haiku";

export interface ClientModelMapping {
  role: string;
  modelId: string;
}

export interface ClientModelMappingSnapshot {
  defaultRole: string;
  mappings: ClientModelMapping[];
}

export interface RoutingProviderView {
  providerId: string;
  providerName: string;
  logoState: ProviderLogoState;
  logoVersion: string | null;
  priority: number;
  capabilities: ApiCapability[];
}

export interface RoutingExclusion {
  providerId: string;
  providerName: string;
  reason: string;
}

export interface RoutingCapabilityChain {
  capability: ApiCapability;
  providerIds: string[];
  providerNames: string[];
  excluded: RoutingExclusion[];
}

export interface RoutingModelView {
  exactModelId: string;
  chains: RoutingCapabilityChain[];
}

export interface RoutingPolicyView {
  protocol: Protocol;
  ownerEnabled: boolean;
  providers: RoutingProviderView[];
  model: RoutingModelView | null;
  priorityWarning: string | null;
}

export interface TakeoverPlan {
  clientId: string;
  path: string;
  originalChecksum: string;
  updatedContents: number[];
  resource?: TakeoverResource;
}

export interface TakeoverResource {
  path: string;
  updatedContents: number[];
}

export interface BackupManifest {
  originalPath: string;
  backupPath: string;
  checksum: string;
}
