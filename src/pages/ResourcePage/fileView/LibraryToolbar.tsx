// 资源库工具栏（自 ResourcePage/index 拆出）：搜索框、回收站入口（带角
// 标）、手机上传按钮（元素由 usePhoneUpload 收口）、库设置按钮、新建按钮。
// 纯渲染件，浏览态与动作由页面注入；库设置按钮的 ref 经 forwardRef 接回
// 页面（外点豁免要用）；回收站视图整条隐藏本工具栏（回收站面板自带完整
// 头部：返回/标题计数/选择/清空）。
import { forwardRef, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Icons } from "../../../components/Icons";
import SearchInput from "../../../components/SearchInput";

interface LibraryToolbarProps {
  search: string;
  onSearchChange: (value: string) => void;
  trashCount: number;
  onToggleTrash: () => void;
  phoneUploadButtonElement: ReactNode;
  settingsOpen: boolean;
  onToggleSettings: () => void;
  onCreate: () => void;
}

export const LibraryToolbar = forwardRef<HTMLButtonElement, LibraryToolbarProps>(
  function LibraryToolbar(props, settingsButtonRef) {
    const { t } = useTranslation();
    return (
      <div className="resource-library-toolbar">
        <div className="page-search">
          <SearchInput
            placeholder={t("resources.search")}
            value={props.search}
            onChange={props.onSearchChange}
          />
        </div>
        <button
          type="button"
          className="ui-card-btn resource-trash-button"
          onClick={props.onToggleTrash}
          aria-pressed={false}
        >
          {Icons.delete}
          <span>{t("resources.trashTitle")}</span>
          {props.trashCount > 0 && <span className="resource-trash-badge">{props.trashCount}</span>}
        </button>
        {props.phoneUploadButtonElement}
        <button
          type="button"
          ref={settingsButtonRef}
          className={`ui-card-btn resource-settings-button${props.settingsOpen ? " active" : ""}`}
          onClick={props.onToggleSettings}
          aria-expanded={props.settingsOpen}
          aria-haspopup="dialog"
        >
          {Icons.settings}
          <span>{t("resources.librarySettings")}</span>
        </button>
        <button type="button" className="ui-card-btn resource-new-button" onClick={props.onCreate}>
          {Icons.add}
          <span>{t("resources.new")}</span>
        </button>
      </div>
    );
  },
);
