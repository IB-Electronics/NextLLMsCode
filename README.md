# NextLLMs Code

AI coding assistant for local projects with parallel subagents and support for your own model gateway.

## Develop locally

Install Node.js, Rust, and the Tauri prerequisites for your system. Windows builds require WebView2.

```sh
npm ci
npm run tauri -- dev
```

## Build on Windows

```sh
npm run tauri -- build --no-bundle
```

The standalone executable is written to `src-tauri/target/release/nextllms-code.exe`. To build the NSIS installer, run `npm run tauri -- build`.

In-app update verification requires the public signing key to be embedded at build time through `NEXTLLMS_UPDATE_PUBLIC_KEY`. Local development builds work without a configured key.

## Test

```sh
npm run test:agent-protocol
```

## License

The desktop client is licensed under the PolyForm Noncommercial License 1.0.0. See [LICENSE](LICENSE). The hosted NextLLMs service is separate from this desktop client.
