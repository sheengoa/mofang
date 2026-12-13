// 资源库设置弹层（工具栏「库设置」）：库路径展示/更换、重复图片审查入口
// （按钮元素由 useResourceDupes 收口传入）、卡片大小控制。纯展示组件——
// 状态与动作都在 ResourcePage / 各 hook（ResourcePage/index.tsx 贴行数守卫，
// JSX 尽量留子文件）。外层 ref 用 forwardRef（点外关闭的 contains 判定
// 需要；StashEditor 同款先例——ref 不经 props，编译器 ref 规则无感）。
import { forwardRef } from "react";
import { useTranslation } from "react-i18next";
import type { ReactNode } from "react";
import { Icons } from "../../../components/Icons";
import { ResourceCardSizeControl } from "./ResourceCardSizeControl";

export const LibrarySettingsPopover = forwardRef<
  HTMLElement,
  {
    onClose: () => void;
    libraryPath: string;
    libraryPathLoading: boolean;
    libraryPathChanging: boolean;
    libraryPathError: string | null;
    onChangeLibraryPath: () => void;
    dupesSettingsButtonElement: ReactNode;
    cardSize: number;
    onCardSizeChange: (size: number) => void;
  }
>(function LibrarySettingsPopover(props, ref) {
  const { t } = useTranslation();
  return (
    <section
      ref={ref}
      className="resource-settings-popover"
      role="dialog"
      aria-label={t("resources.librarySettings")}
    >
      <div className="resource-settings-header">
        <strong>{t("resources.librarySettings")}</strong>
        <button
          type="button"
          className="resource-icon-button"
          onClick={props.onClose}
          aria-label={t("common.close")}
          title={t("common.close")}
        >
          {Icons.close}
        </button>
      </div>
      <code className="resource-settings-path" title={props.libraryPath}>
        {props.libraryPathLoading
          ? t("common.loading")
          : props.libraryPath || t("resources.libraryPathError")}
      </code>
      <p className="resource-settings-hint">{t("resources.libraryPathHint")}</p>
      {props.libraryPathError && (
        <span className="resource-settings-error" role="alert">
          {props.libraryPathError}
        </span>
      )}
      <div className="resource-settings-actions">
        <button
          type="button"
          className="resource-secondary-button"
          onClick={props.onChangeLibraryPath}
          disabled={props.libraryPathLoading || props.libraryPathChanging}
        >
          {Icons.edit}
          <span>
            {props.libraryPathChanging
              ? t("common.saving")
              : t("resources.changeLibraryPath")}
          </span>
        </button>
        {props.dupesSettingsButtonElement}
      </div>
      <ResourceCardSizeControl cardSize={props.cardSize} onChange={props.onCardSizeChange} />
    </section>
  );
});
