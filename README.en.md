<div align="center">

<img src="assets/logo/localgate-logo.svg" width="72" alt="LocalGate logo" />

<h1>LocalGate</h1>

<p><strong>One client, every provider. One gateway, uninterrupted routing.</strong><br/>LocalGate is a local-first AI model gateway: clients stay stable while providers, candidate chains, and Owner policies are orchestrated by the gateway. Current releases target macOS Apple Silicon.</p>

<p>
  <a href="README.md">简体中文</a>
  · <a href="#install">Download</a>
  · <a href="docs/ARCHITECTURE.md">Architecture</a>
</p>

<img src="assets/readme/overview.png" width="960" alt="LocalGate runtime overview" />

</div>

## Highlights

LocalGate lets one client access and use models from multiple providers. When one model has several providers, requests fail over automatically during upstream failures, and an Owner provider is preferred again after recovery. For Codex accounts without hosted image generation, LocalGate also provides a local MCP image service.

### One client, multiple providers

You can publish and use models from different providers inside Codex:

| Model | Upstream provider |
| --- | --- |
| DeepSeek | Provider A |
| GLM | Provider B |
| GPT | Provider C |

The client is configured once for LocalGate. After you choose a model, LocalGate routes the request to the matching provider—no client reconfiguration for each model.

### Multiple providers for one model, with automatic failover

A single model can also be provided by multiple providers:

| Model | Candidate chain |
| --- | --- |
| GPT | Provider C → Provider A → Provider B |

If Provider C temporarily fails, is rate-limited, or fails validation, LocalGate automatically moves to the next available provider. The task keeps running and the client stays unchanged.

### Owner mechanism: prefer your primary, switch back after recovery

You can enable Owner for the first-priority provider in a candidate chain:

- While Owner is healthy, requests prefer Owner;
- If Owner becomes unhealthy, LocalGate falls back to later candidates;
- After Owner recovers, routing switches back automatically.

### Codex MCP image generation

When Codex takes over through LocalGate, LocalGate injects a local `localgate_images` MCP service:

- The tool is fixed as `generate_image`, and the model is fixed as `gpt-image-2`;
- Providers reuse the existing OpenAI-compatible configuration; only the `OpenAI Image Generation` capability needs to be declared;
- Image requests use provider priority, proxy policy, encrypted API-key storage, and candidate-chain failover;
- Generated images are saved locally, and MCP returns a Markdown local path that Codex can display inline;
- Provider API keys are not written into Codex configuration, and large base64 image payloads are not returned to model context.


## Why LocalGate?

If you use Codex, OpenCode, Claude Code, Claude Desktop, or similar tools while also working with several model providers, these problems repeat quickly:

| Common pain point | How LocalGate helps |
| --- | --- |
| Every client needs its own Base URL, API key, and model configuration | Clients point to one OpenAI- or Anthropic-compatible local endpoint; provider configuration is centralized in LocalGate |
| A provider failure, rate limit, or validation error interrupts the current task | A model can have multiple provider candidates and fail over automatically |
| You want to prefer an official or primary provider without getting stuck when it fails | Owner providers are preferred when available and switch back automatically after recovery |
| Changing client configuration feels risky | Takeover creates a plan and keeps original-file checks; nothing is written until you confirm |
| Client-side errors do not reveal where a request was routed | Request records show protocol, model, provider, status, latency, and request ID |
| Provider capabilities and availability are scattered across dashboards | The provider list shows enabled, validated, and protocol-capable services in one place |

In short, LocalGate separates **what the client is configured to call** from **where the request is actually routed**, so clients stay stable while routing policy can change.

## Interface preview

The screenshots below are taken from the current application UI.

<table>
  <tr>
    <td width="50%">
      <img src="assets/readme/overview.png" alt="LocalGate runtime overview" />
      <p align="center"><sub>Review request volume, success rate, and first-token latency</sub></p>
    </td>
    <td width="50%">
      <img src="assets/readme/providers.png" alt="LocalGate providers screen" />
      <p align="center"><sub>Manage OpenAI-compatible and Anthropic-compatible providers</sub></p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <img src="assets/readme/clients.png" alt="LocalGate client access screen" />
      <p align="center"><sub>Check takeover state, role mappings, and model routing priority</sub></p>
    </td>
    <td width="50%">
      <img src="assets/readme/requests.png" alt="LocalGate request records screen" />
      <p align="center"><sub>Inspect routing, tokens, latency, and status per request</sub></p>
    </td>
  </tr>
</table>

## Key features

### Multi-provider access

- Configure multiple OpenAI-compatible or Anthropic-compatible providers;
- Customize Base URL, full URL, API key, website logo, and system-proxy policy;
- Validate provider addresses and API keys first; unavailable, rate-limited, or temporarily unreadable model catalogs do not block provider onboarding, and the validation model is optional;
- Store provider configuration, request records, and model catalogs locally.

### Client takeover

LocalGate can generate takeover configuration for:

- Codex CLI;
- OpenCode;
- Claude CLI;
- Claude Desktop.

A takeover plan is produced before writing anything. The user must confirm it, original file checks are retained, and each client can map locally published models. Publishing no longer requires a model to be currently available; pending or unavailable models can be published, while the UI continues to show provider counts and risk status.

### Codex MCP image generation

Added after `v0.1.0`:

- Codex takeover automatically injects the `localgate_images` MCP;
- Tool parameters support `prompt`, `size`, `quality`, and `output_format`;
- Upstream requests use the OpenAI Images-compatible format;
- Each request generates one image, saves it locally, and lets Codex render it from the local path;
- Image metadata and request lifecycle records are stored in local SQLite for troubleshooting;
- The first version does not support image editing, inpainting, reference images, or batch generation.

### Model routing

- The same model ID is aggregated into one client-facing model;
- One model can have multiple provider candidates;
- Provider order defines the default routing priority;
- The Owner switch applies to the first-priority provider;
- Failed upstreams fall over to later candidates;
- Retryable failures enter a 5-minute cooldown, then are probed again with a real request;
- Recovered Owner providers switch back automatically.

### Observability

- The overview shows request volume, model distribution, latency bands, first-response metrics, and token trends;
- Gateway latency supports the last 1 hour, 6 hours, 12 hours, 1 day, 1 week, and 1 month; values are internally converted to minute precision;
- “Ingress handling” measures only LocalGate’s local processing time, while “provider first response” measures the upstream first response separately;
- Request records expose protocol, model, provider, status, latency, and request ID;
- Router status is visible in the app sidebar and macOS menu bar tray.

### Balance queries

- Configure balance queries per provider;
- Use built-in APIs or custom scripts;
- Amounts are shown by currency without merging across currencies;
- Balance failures do not mark routing providers as unhealthy.

## Local endpoints

| Protocol | Default address |
| --- | --- |
| OpenAI-compatible | `http://127.0.0.1:8317` |
| Anthropic-compatible | `http://127.0.0.1:8318` |

Clients point to the local endpoint instead of storing every provider’s real address.

## Install

### Download

Download the latest macOS Apple Silicon package from [GitHub Releases](../../releases):

- `LocalGate_<version>_aarch64.dmg`
- `SHA256SUMS`

Install steps:

1. Open the DMG;
2. Drag `LocalGate.app` into `Applications`;
3. Launch LocalGate from Launchpad or Applications.

Current builds use ad-hoc signing and are not Apple-notarized. If macOS warns about an unidentified developer, right-click the app and choose **Open**, or confirm it under **System Settings > Privacy & Security**.

> Security note: download packages only from this repository’s GitHub Releases and verify SHA-256 before installing.

### Automated releases

Maintainers can push a tag in `v*.*.*` format. GitHub Actions builds the DMG and publishes it to GitHub Releases:

```bash
git tag v0.1.1
git push origin v0.1.1
```

### Build from source

macOS requires Node.js 20+, Rust stable, and Xcode Command Line Tools:

```bash
npm ci
npm run tauri build
```

Artifacts:

```text
src-tauri/target/release/bundle/macos/LocalGate.app
src-tauri/target/release/bundle/dmg/LocalGate_<version>_aarch64.dmg
```

To build only the `.app` bundle:

```bash
npm run tauri build -- --bundles app
```

## Local development

Install dependencies and start development mode:

```bash
npm ci
npm run tauri dev
```

Useful commands:

```bash
npm run typecheck       # TypeScript check
npm test                # Frontend tests
npm run build           # Frontend production build
npm run rust:fmt        # Rust format check
npm run rust:test       # Rust tests
```

See [ARCHITECTURE.md](docs/ARCHITECTURE.md) for module boundaries and request-flow details.

## Project structure

```text
.
├── docs/design                 # UI design system, prototypes, and design records
├── src                         # React frontend
│   ├── app                     # Application shell and navigation
│   ├── components              # Shared UI components
│   ├── features                # Domain pages and functionality
│   ├── lib                     # Tauri command wrappers and type contracts
│   └── styles                  # Design tokens and global styles
├── src-tauri                   # Rust desktop app and Router Core
│   ├── src/commands            # Tauri IPC layer
│   ├── src/domain              # Provider and routing models
│   ├── src/router              # Local gateway, health, and forwarding
│   ├── src/clients             # Client takeover plans
│   ├── src/storage             # Config, model catalog, and request storage
│   └── tests                   # Rust integration tests
├── scripts/qa/legacy           # Legacy QA and UI comparison scripts
└── .github/workflows           # CI and release workflows
```

## Privacy and data

- Provider configuration, model catalogs, request records, image records, and balance settings are stored locally;
- On macOS, API credentials use system Keychain-backed encryption;
- MCP-generated images are stored in the local application data directory; deleting an image record also deletes its local file;
- Router requests go only to user-configured provider addresses;
- Balance queries access only explicitly configured endpoints or script targets;
- LocalGate does not send API keys, request bodies, or telemetry to servers controlled by the authors.

## Contributing

Read [CONTRIBUTING.md](docs/CONTRIBUTING.md) before opening an issue or pull request. Keep changes focused, update tests when needed, and preserve Chinese UI copy.

## Security

Report vulnerabilities through [SECURITY.md](docs/SECURITY.md). Do not publish sensitive details in public issues.

## License

Released under the [MIT License](LICENSE).
