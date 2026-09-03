import { useCallback, useEffect, useMemo, useState } from "react";
import { RefreshCw } from "lucide-react";
import { commands } from "../../lib/commands";
import type { ClientModelCandidate, ClientModelMapping, ClientView, SaveClientModelsResult } from "../../lib/contracts";
import { chooseClientId, derivePrimaryAction, selectedClientModels } from "./clientAccessPresentation";
import { ClientFocusCard } from "./ClientFocusCard";
import { ClientModelDrawer } from "./ClientModelDrawer";
import { ClientMappingDrawer } from "./ClientMappingDrawer";
import { ClientRoutingWorkbench } from "./ClientRoutingWorkbench";
import { chooseRoutingModel } from "./clientRoutingView";
import { ClientSideConsole } from "./ClientSideConsole";
import { PageHeader } from "../../components/PageHeader";

function errorText(reason: unknown) {
  return reason instanceof Error ? reason.message : String(reason);
}

export function ClientAccessPage() {
  const [clients, setClients] = useState<ClientView[]>([]);
  const [selectedClientId, setSelectedClientId] = useState<string | null>(null);
  const [candidates, setCandidates] = useState<ClientModelCandidate[]>([]);
  const [mappings, setMappings] = useState<ClientModelMapping[]>([]);
  const [defaultMappingRole, setDefaultMappingRole] = useState("sonnet");
  const [selectedModelId, setSelectedModelId] = useState<string | null>(null);
  const [candidateLoading, setCandidateLoading] = useState(false);
  const [candidateError, setCandidateError] = useState("");
  const [candidateVersion, setCandidateVersion] = useState(0);
  const [modelsExpanded, setModelsExpanded] = useState(false);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState<string | null>(null);
  const [drawer, setDrawer] = useState<{ client: ClientView; trigger: HTMLButtonElement } | null>(null);

  const loadClients = useCallback(async () => {
    try {
      const items = await commands.listClients();
      setClients(items);
      setSelectedClientId((current) => chooseClientId(items, current));
      setError("");
    } catch (reason) {
      setError(errorText(reason));
    }
  }, []);

  useEffect(() => {
    void loadClients();
  }, [loadClients]);

  useEffect(() => {
    if (!selectedClientId) {
      setCandidates([]);
      setMappings([]);
      setCandidateLoading(false);
      return;
    }

    let active = true;
    setCandidateLoading(true);
    setCandidateError("");
    setModelsExpanded(false);
    if (selectedClientId === "claude" || selectedClientId === "claude_desktop") {
      Promise.all([
        commands.listClientModelCandidates(selectedClientId),
        commands.getClientModelMappings(selectedClientId),
      ])
        .then(([items, mappingSnapshot]) => {
          if (!active) return;
          setCandidates(items);
          setMappings(mappingSnapshot.mappings);
          setDefaultMappingRole(mappingSnapshot.defaultRole);
        })
        .catch((reason) => {
          if (!active) return;
          setCandidates([]);
          setMappings([]);
          setCandidateError(errorText(reason));
        })
        .finally(() => {
          if (active) setCandidateLoading(false);
        });
    } else {
      commands.listClientModelCandidates(selectedClientId)
        .then((items) => {
          if (active) setCandidates(items);
        })
        .catch((reason) => {
          if (!active) return;
          setCandidates([]);
          setMappings([]);
          setCandidateError(errorText(reason));
        })
        .finally(() => {
          if (active) setCandidateLoading(false);
        });
    }

    return () => {
      active = false;
    };
  }, [candidateVersion, selectedClientId]);

  useEffect(() => {
    setSelectedModelId((current) => current?.trim() || chooseRoutingModel(candidates, null));
  }, [candidates, selectedClientId]);

  const selectedClient = useMemo(
    () => clients.find((client) => client.id === selectedClientId) ?? null,
    [clients, selectedClientId],
  );
  const publishedModels = useMemo(() => selectedClientModels(candidates), [candidates]);

  async function refreshAll() {
    await loadClients();
    setCandidateVersion((value) => value + 1);
  }

  async function restore(client: ClientView) {
    setBusy(client.id);
    setError("");
    try {
      await commands.restoreClient(client.id);
      await refreshAll();
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setBusy(null);
    }
  }

  async function handleSaved(client: ClientView, result: SaveClientModelsResult) {
    setError("");
    await refreshAll();
    if (client.managed || !client.installed || result.failedModelIds.length > 0) return;
    if (result.publishedModelIds.length === 0) {
      setError("请至少选择一个可用模型后再启用接管");
      return;
    }
    setBusy(client.id);
    try {
      const plan = await commands.previewClientTakeover(client.id);
      await commands.applyClientTakeover(plan);
      await refreshAll();
    } catch (reason) {
      setError(errorText(reason));
    } finally {
      setBusy(null);
    }
  }

  function handlePrimaryAction(client: ClientView, trigger: HTMLButtonElement) {
    if (derivePrimaryAction(client).kind === "reload") {
      void refreshAll();
      return;
    }
    setDrawer({ client, trigger });
  }

  function handleClientSelect(clientId: string) {
    setSelectedModelId(null);
    setSelectedClientId(clientId);
  }

  return (
    <div className="client-access-page">
      <PageHeader
        actions={<button
          aria-label="重新扫描"
          className="icon-button"
          disabled={busy !== null}
          onClick={() => void refreshAll()}
          title="重新扫描"
          type="button"
        >
          <RefreshCw aria-hidden="true" size={17} />
        </button>}
        className="client-access-header"
        title="客户端接入"
      />

      {error && <p className="form-error client-access-error" role="alert">{error}</p>}

      {selectedClient ? (
        <>
        <section aria-label="客户端接入焦点台" className="client-focus-layout">
          <ClientFocusCard
            client={selectedClient}
            error={candidateError}
            expanded={modelsExpanded}
            loading={candidateLoading}
            models={candidates}
            onExpandedChange={setModelsExpanded}
            onModelSelect={setSelectedModelId}
            onRetry={() => setCandidateVersion((value) => value + 1)}
            selectedModelId={selectedModelId}
            mappings={mappings}
            defaultRole={defaultMappingRole}
          />
          <ClientSideConsole
            busyClientId={busy}
            clients={clients}
            mappingCount={mappings.filter((mapping) => mapping.modelId).length}
            onPrimaryAction={handlePrimaryAction}
            onRestore={(client) => void restore(client)}
            onSelect={handleClientSelect}
            selectedClient={selectedClient}
            selectedModels={publishedModels}
          />
        </section>
        <ClientRoutingWorkbench
          client={selectedClient}
          models={candidates}
          onSelectedModelChange={setSelectedModelId}
          refreshVersion={candidateVersion}
          selectedModelId={selectedModelId}
        />
        </>
      ) : (
        <section aria-label="客户端接入焦点台" className="client-focus-loading" role="status">
          <strong>正在扫描客户端</strong>
          <span>读取 Codex、Claude CLI、Claude Desktop 和 OpenCode 的默认配置路径</span>
        </section>
      )}

      {drawer && (
        drawer.client.id === "claude" || drawer.client.id === "claude_desktop" ? (
          <ClientMappingDrawer
            client={drawer.client}
            onClose={() => setDrawer(null)}
            onSaved={(result) => handleSaved(drawer.client, result)}
            open
            trigger={drawer.trigger}
          />
        ) : (
          <ClientModelDrawer
            client={drawer.client}
            onClose={() => setDrawer(null)}
            onSaved={(result) => handleSaved(drawer.client, result)}
            open
            trigger={drawer.trigger}
          />
        )
      )}
    </div>
  );
}
