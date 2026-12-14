// 「缺失」筛选视图的操作条（自 ResourcePage/index 拆出）：重新检查（实时
// 对账救回）与批量清理入口。纯展示件，动作由页面注入。
import { useTranslation } from "react-i18next";
import { Icons } from "../../../components/Icons";

interface MissingActionBarProps {
  count: number;
  recheckRunning: boolean;
  onRecheck: () => void;
  onCleanup: () => void;
}

export function MissingActionBar(props: MissingActionBarProps) {
  const { t } = useTranslation();
  return (
    <div className="resource-missing-bar" role="status">
      <span className="resource-missing-bar-mark" aria-hidden="true" />
      <span>{t("resources.missingBarText", { count: props.count })}</span>
      <span className="resource-missing-bar-grow" />
      <button
        type="button"
        className="ui-card-btn ui-card-btn-sm"
        disabled={props.recheckRunning}
        onClick={props.onRecheck}
      >
        {Icons.recent}
        <span>{props.recheckRunning ? t("resources.rechecking") : t("resources.recheck")}</span>
      </button>
      <button
        type="button"
        className="ui-card-btn ui-card-btn-sm ui-card-btn-danger"
        disabled={props.count === 0}
        onClick={props.onCleanup}
      >
        {Icons.delete}
        <span>{t("resources.cleanAllMissing")}</span>
      </button>
    </div>
  );
}
