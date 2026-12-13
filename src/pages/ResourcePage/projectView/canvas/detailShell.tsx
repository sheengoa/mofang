// 详情窗三段式骨架与段落头（自 DetailWindow.tsx 拆出）：头部标题/主体
// 内部滚动/动作区钉底；portal 到 body 脱离画布裁剪与 transform 坐标系
// （与旧 DetailDialog 同挂载策略）。各详情分片共用；对外出口仍走
// DetailWindow.tsx。
import { useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { Icons } from "../../../../components/Icons";
import { useEscapeKey } from "../../../../hooks/useEscapeKey";

/** 三段式骨架：头部标题/主体内部滚动/动作区钉底；portal 到 body 脱离
 *  画布裁剪与 transform 坐标系（与旧 DetailDialog 同挂载策略）。 */
export function DetailWindow({ title, accent, children, foot, onClose, back }: {
  title: React.ReactNode;
  accent: string;
  children: React.ReactNode;
  foot?: React.ReactNode;
  onClose(): void;
  /** 返回上一窗（输入卡跳入时显示 ‹ 返回键，用户定案「跳过去也要跳回
   *  来」）；缺省无返回键。 */
  back?: { onBack(): void };
}) {
  const { t } = useTranslation();
  // Esc 关最上层（无二级面板，直接关）。收口在 useEscapeKey：原手写挂在
  // window 层，换 document 层后先于 window 快捷键触发；window 层无其他
  // Escape 消费方（Delete 专用），分层结果不变。
  useEscapeKey(onClose);
  return createPortal(
    <div className="pdetail-overlay" onPointerDown={(e) => { if (e.target === e.currentTarget) onClose(); }}>
      <div className="pdetail" style={{ "--pdetail-accent": accent } as React.CSSProperties}>
        <div className="pdetail-head">
          {back && (
            <button
              type="button"
              className="pdetail-back"
              title={t("project.detail.back")}
              aria-label={t("project.detail.back")}
              onClick={back.onBack}
            >
              {Icons.arrowLeft}
            </button>
          )}
          <span className="pdetail-kind">{title}</span>
          <button type="button" className="pdetail-close" aria-label={t("common.close")} onClick={onClose}>
            {Icons.close}
          </button>
        </div>
        <div className="pdetail-body">{children}</div>
        {foot && <div className="pdetail-foot">{foot}</div>}
      </div>
    </div>,
    document.body,
  );
}

/** 通用段落头：段名 + 计数 + 右侧附加（折叠箭头/懒加载提示）。折叠箭头
 *  用 SVG chevron（U+25B8/25BE 字符三角在部分 Windows WebView 字体栈里
 *  渲染成 tofu 方框——用户实测截图）。 */
export function DetailSection({ label, count, extra, children, foldable, defaultFold }: {
  label: string;
  count?: React.ReactNode;
  extra?: React.ReactNode;
  children: React.ReactNode;
  foldable?: boolean;
  defaultFold?: boolean;
}) {
  const { t } = useTranslation();
  const [folded, setFolded] = useState(!!defaultFold);
  return (
    <section className="pdetail-sec">
      <div className="pdetail-sec-h">
        <span className="pdetail-sec-t">{label}</span>
        {count != null && <span className="pdetail-sec-c">{count}</span>}
        {foldable ? (
          <button type="button" className="pdetail-sec-fold" aria-label={t(folded ? "project.detail.expand" : "project.detail.collapse")} onClick={() => setFolded((v) => !v)}>
            {folded ? Icons.chevronRight : Icons.chevronDown}
          </button>
        ) : null}
        {extra}
      </div>
      {!folded && children}
    </section>
  );
}
