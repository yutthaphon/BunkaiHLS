import { Component, type ErrorInfo, type ReactNode, StrictMode } from "react";
import { createRoot } from "react-dom/client";
import App from "./App";
import "./index.css";

interface ErrorBoundaryState {
  hasError: boolean;
  message: string;
}

class StudioErrorBoundary extends Component<{ children: ReactNode }, ErrorBoundaryState> {
  state: ErrorBoundaryState = { hasError: false, message: "" };

  static getDerivedStateFromError(error: Error): ErrorBoundaryState {
    return { hasError: true, message: error?.message || String(error) };
  }

  componentDidCatch(error: Error, info: ErrorInfo) {
    console.error("[BunkaiHLS Studio ErrorBoundary]", error, info);
  }

  render() {
    if (this.state.hasError) {
      return (
        <div
          style={{
            height: "100vh",
            width: "100vw",
            display: "flex",
            flexDirection: "column",
            alignItems: "center",
            justifyContent: "center",
            backgroundColor: "#0f1117",
            color: "#e2e8f0",
            padding: "24px",
            textAlign: "center",
            gap: "12px",
          }}
        >
          <div style={{ fontSize: "18px", fontWeight: 600 }}>BunkaiHLS Studio UI encountered an error</div>
          <div
            style={{
              fontSize: "12px",
              color: "#94a3b8",
              maxWidth: "560px",
              wordBreak: "break-word",
              background: "rgba(255,255,255,0.04)",
              border: "1px solid rgba(255,255,255,0.1)",
              borderRadius: "8px",
              padding: "10px 14px",
              fontFamily: "monospace",
            }}
          >
            {this.state.message}
          </div>
          <div style={{ fontSize: "12px", color: "#64748b" }}>
            Background transcoding and uploads continue safely in the Rust process.
          </div>
          <button
            type="button"
            onClick={() => window.location.reload()}
            style={{
              marginTop: "6px",
              padding: "8px 16px",
              borderRadius: "8px",
              border: "1px solid rgba(56,189,248,0.45)",
              background: "rgba(14,165,233,0.2)",
              color: "#e0f2fe",
              fontSize: "13px",
              fontWeight: 600,
              cursor: "pointer",
            }}
          >
            Reload Studio UI
          </button>
        </div>
      );
    }
    return this.props.children;
  }
}

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <StudioErrorBoundary>
      <App />
    </StudioErrorBoundary>
  </StrictMode>
);
