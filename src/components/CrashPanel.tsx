// 崩溃面板：根错误边界（main.tsx 的 RootErrorBoundary）与启动兜底（boot
// 失败，见 main.tsx 文件尾）共用同一块不透明面板与自救入口。独立成文件：
// main.tsx 是无导出入口，react-refresh/only-export-components 禁止入口内
// 定义组件（fast refresh 需要模块边界）。
export function CrashPanel() {
  return (
    <div
      style={{
        position: "fixed",
        inset: "20px", // 与 --window-shadow-margin / WINDOW_SHADOW_MARGIN 一致
        background: "#FFFFFF",
        borderRadius: 18,
        display: "flex",
        flexDirection: "column",
        alignItems: "center",
        justifyContent: "center",
        gap: 12,
        fontFamily: "'Noto Sans SC', 'PingFang SC', 'Microsoft YaHei', sans-serif",
      }}
    >
      <div style={{ color: "#1C1C1E", fontSize: 14 }}>界面出现异常</div>
      <button
        onClick={() => location.reload()}
        style={{
          padding: "8px 28px",
          borderRadius: 10,
          border: "none",
          background: "#FFFFFF",
          boxShadow:
            "0 1px 3px rgba(0,0,0,0.06), 0 2px 10px rgba(0,0,0,0.10), 0 0 0 0.5px rgba(0,0,0,0.04)",
          color: "#1C1C1E",
          fontSize: 12,
          fontWeight: 600,
          cursor: "pointer",
        }}
      >
        重新加载
      </button>
    </div>
  );
}
