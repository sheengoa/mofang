// 数字键速贴键帽：列表前 9 条的行首键帽，固定落在 footer 首行（时间 /
// 来源标签）行首，与 useRadialNumberPaste 的「按 1-9 粘贴第 N 条」映射
// 一一对应，零悬浮遮挡。footer 可见性已在 index 侧并入 index < 9——
// 无时间元数据的条目（如分组视图下的短语）也保底渲染出键帽行。纯视觉
// 锚点——真实拦截口径（空搜索框、非 IME 合成）在 hook；搜索词非空时
// 由列表级 .searching 类整体隐藏，键帽不能宣示此刻不成立的映射。
import { useTranslation } from "react-i18next";

export default function QuickPasteBadge({ n }: { n: number }) {
  const { t } = useTranslation();
  return (
    <span className="radial-menu-item-kbd" title={t("radialMenu.quickPasteHint")}>
      {n}
    </span>
  );
}
