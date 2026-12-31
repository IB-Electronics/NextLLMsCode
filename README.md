<p align="center">
  <img src="docs/images/mark.png" width="112" alt="NextLLMs Code">
</p>
<h1 align="center">NextLLMs Code</h1>
<p align="center">
  <strong>From a question to a working change, right in your project.</strong><br>
  Ask AI to explore your code, plan an edit, and show you the diff in one desktop workspace.
</p>

<p align="center">
  <a href="https://github.com/IB-Electronics/NextLLMsCode/releases/tag/v0.5.0"><img alt="Release v0.5.0" src="https://img.shields.io/badge/release-v0.5.0-ff7849?style=for-the-badge&logo=github"></a>
  <img alt="Tauri 2" src="https://img.shields.io/badge/Tauri-2-52cddd?style=for-the-badge&logo=tauri">
  <img alt="Rust" src="https://img.shields.io/badge/Rust-282833?style=for-the-badge&logo=rust">
  <img alt="TypeScript" src="https://img.shields.io/badge/TypeScript-3178c6?style=for-the-badge&logo=typescript&logoColor=white">
  <a href="LICENSE"><img alt="PolyForm Noncommercial" src="https://img.shields.io/badge/PolyForm-Noncommercial-775489?style=for-the-badge"></a>
</p>

<p align="center">
  <strong><a href="https://github.com/IB-Electronics/NextLLMsCode/releases/download/v0.5.0/NextLLMs-Code-Installer.exe">Download for Windows â†“</a></strong> &nbsp; Â· &nbsp;
  <a href="#quick-start">Quick start</a> &nbsp; Â· &nbsp;
  <a href="#models-and-context">Models</a> &nbsp; Â· &nbsp;
  <a href="#skills">Skills</a> &nbsp; Â· &nbsp;
  <a href="#privacy-and-control">Privacy</a> &nbsp; Â· &nbsp;
  <a href="#parallel-agents">Parallel agents</a> &nbsp; Â· &nbsp;
  <a href="#build-from-source">Build from source</a> &nbsp; Â· &nbsp;
  <a href="https://github.com/IB-Electronics/NextLLMsCode/releases">Release notes</a>
</p>

<img src="docs/images/workspace.png" width="100%" alt="NextLLMs Code in dark mode with the Orbit landing page conversation open and the editor closed">

<p align="center"><sub>Orbit, a sample project in the desktop interface. The conversation uses demo data. &nbsp; Â· &nbsp; <a href="#snow-theme">View with snow â†“</a></sub></p>

## Quick start

1. **Run the [Windows executable](https://github.com/IB-Electronics/NextLLMsCode/releases/tag/v0.5.0)** with Microsoft Edge WebView2 installed.
2. **Choose a provider.** Sign in with a NextLLMs account that has Code access, or connect your own HTTPS gateway with an API key and model ID. Gateway requests go to your provider and may incur charges.
3. **Open a project folder.** Select **Plan** and try the prompt below. Review the plan before switching to an editing mode.

> Find where the homepage gets its colors. Plan a dark theme that respects the visitorâ€™s system preference. Tell me which files would change and how to test it.

## Models and context

<img src="docs/images/model-context.png" width="100%" alt="Model menu grouped by provider beside a context window with sample input tokens and model capacity">

<p align="center"><sub>Desktop v0.4.29 with sample models and usage data. Your selection depends on your plan and provider.</sub></p>

**Switch models mid-conversation.** Search by name or browse by provider. The NextLLMs catalog includes GPT, Claude, Gemini, DeepSeek and Kimi models. Adjust reasoning effort on supported models, or connect an OpenAI Chat Completions or Anthropic Messages gateway.

**Check model capacity.** Click the ring beside the reasoning selector to see the context limit for the selected model and the most recent reported input token count for that model in the chat. The display leaves missing values blank. Custom gateways can lack compatible capacity metadata. For output usage and cost when available, open **Response details** under a reply.

## Skills

Turn a recurring task into a slash command. If you already use Claude Code skills, you can import compatible `SKILL.md` packages into the desktop library on this computer. Use a slash command at the start of your message. The model receives the instructions when you invoke the skill. Python scripts run locally through the terminal approval flow.

<img src="docs/images/skill-library.png" width="100%" alt="Local skills settings with folder and ZIP import, a toggle and remove icon">

**Try the examples above.** Download or clone this repository. In **Settings â†’ Skills â†’ Import folder**, choose one of the folders below. You can also import a ZIP containing a single skill. Type `/` at the start of a message to select an enabled command.

| Example skill | Try it in chat |
| --- | --- |
| [design-review](examples/skills/design-review/SKILL.md) | `/design-review Check the sign-in form for keyboard users.` |
| [release-notes](examples/skills/release-notes/SKILL.md) | `/release-notes Summarize this diff for customers.` |

<details>
<summary><strong>What carries over from Claude Code?</strong></summary>

The importer reads the Markdown instructions, name, description and invocation flags such as `disable-model-invocation` and `user-invocable`. Claude-specific hooks, agent, context and model settings are ignored. An `allowed-tools` entry does not grant tool permissions. Review the package in the import dialog before saving it locally.

</details>

## Inside the workspace

| When you want toâ€¦ | Try this |
| --- | --- |
| Understand a project | Use **Plan** to explore files without writing changes. |
| Control each edit | Choose **Ask** to review proposed edits and commands. |
| Work through a change | Choose **Code** for direct project edits. Local commands still require approval. |
| Check the result | Inspect the Git diff or open an isolated static HTML preview. Scripts and network access are disabled in the preview. |
| Understand a long session | Open **Response details** for model, token usage, duration and reported cost when available. Use `/compact` to summarize a finished conversation. |

## Parallel agents

<img src="docs/images/agents.svg" width="100%" alt="One lead agent assigns three read-only checks for layout, accessibility and tests, then combines their findings into one review.">

Request subagents explicitly with `/agents`. Up to three can inspect different parts of the project at once. They return their findings to the lead agent, which coordinates any edits under the selected permissions.

> /agents Review the new dark theme. Have one agent check the layout, one check contrast and keyboard focus, and one look for missing tests. Give me a single prioritized list.

## Privacy and control

| What you control | How the desktop client handles it |
| --- | --- |
| **Chat history** | The Windows desktop client [encrypts local conversations](src-tauri/src/chat_storage.rs) with AES-256-GCM and stores the key in Windows Credential Manager. Existing chat files are migrated as the app loads them. Keep access to the original Windows credentials when recovering chat files. Relevant messages and project context are still sent for inference. |
| **Project access** | The [file tools](src-tauri/src/agent.rs) block common sensitive paths such as `.env`, `.ssh` and `.git`. Check what you paste or attach, since ordinary files can contain secrets too. |
| **Your gateway** | Connect directly from the login screen without a NextLLMs account. On Windows, the [local gateway](src-tauri/src/gateway.rs) stores credentials in the OS credential store. Remote endpoints require HTTPS. |

For managed OpenRouter requests, NextLLMs requests zero data retention and disables data collection in the routing settings. This applies to that route only. Check your chosen providerâ€™s retention and training policies before sending sensitive material.

## Snow theme

<img src="docs/images/workspace-snow.png" width="100%" alt="The same Orbit chat with falling snow, a snow-covered input box and a snowman in the lower left corner">

<p align="center"><sub>Toggle <strong>Settings â†’ General â†’ Snow theme</strong> to switch between the two views. Try picking up the snowman.</sub></p>

## Build from source

Install Node.js, Rust and the Tauri prerequisites for your system. Run these commands from the repository root.

```sh
npm ci
npm run tauri -- dev
```

<details>
<summary><strong>Tests and Windows builds</strong></summary>

```sh
npm run test:agent-protocol
npm run build
npm run tauri -- build --no-bundle
```

The executable is written to `src-tauri/target/release/nextllms-code.exe`. Run `npm run tauri -- build` to create the NSIS installer.

In-app update verification requires the public signing key to be embedded at build time through `NEXTLLMS_UPDATE_PUBLIC_KEY`. Local development builds work without a configured key.

</details>

## License

The desktop client is available under the [PolyForm Noncommercial License 1.0.0](LICENSE). The hosted NextLLMs service is separate from this client.
