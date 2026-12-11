import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";

// Placeholder shell (P2). The Rust engine (transfer-core) is linked
// in-process via Tauri commands; this UI only renders snapshots and
// sends intents — never bytes. See docs/05-architecture.md.
export default function App() {
  const [version, setVersion] = useState<string>("…");

  useEffect(() => {
    invoke<string>("engine_version")
      .then(setVersion)
      .catch(() => setVersion("engine not wired yet (P2)"));
  }, []);

  return (
    <main style={{ fontFamily: "system-ui", padding: 24 }}>
      <h1>EasyTransfer</h1>
      <p>Send any file, any size, to any device. Resumable. TV-friendly.</p>
      <p>Engine version: {version}</p>
    </main>
  );
}
