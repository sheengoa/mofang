// 片段详情分片（自 DetailWindow.tsx 拆出）：输入按口分组折叠、横滑条带
// （竖向滚轮映射横向滚动）、一图一卡展开（单实体逐张/组逐成员）、移除
// 先确认、批量挂靠浮层、可点击视频产出预览（灯箱播放）、片段详情体。
import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Icons } from "../../../../components/Icons";
import type { ProjectNodeLink } from "../../../../stores/projectStore";
import { joinLibraryPath } from "../../../../domain/projectView";
import type { EntityPhKind } from "./types";
import { MediaRefLightbox, type MediaRefPreview } from "../../../../components/MediaRefLightbox";
import { ResourceFileImage, ResourceVideoPoster } from "../../../../components/ResourceMedia";
import { ConfirmDialog } from "../../../../components/ConfirmDialog";
import type { DetailWindowOps } from "./detailTypes";
import { DetailSection, DetailWindow } from "./detailShell";
import { entityThumbPaths } from "./detailEntityData";

/** 片段输入分组：按口聚合（角色/场景/道具/提示词/剧本/其他），组头计数
 *  + 折叠；每组一行横滑条带陈列全部输入（用户定案「有多少陈列清楚，
 *  多了滚轮左右滑」）。一图一卡：单实体逐张参考图各成一卡、组逐成员各
 *  成一卡（卡名=成员名），图按原始比例完整展示（复用画布图像逻辑）；
 *  点卡片跳对应详情窗（头部返回键跳回来）；移除键=右上角悬浮小图标
 *  （hover 显形）+ 确认框；暂存占位卡=虚线图标块。 */

/** 横滑条带：竖向滚轮增量映射为横向滚动（React 根代理的 wheel 是被动
 *  监听，preventDefault 需原生非被动监听）；条带装得下时不拦截，页面
 *  照常竖滚。 */
function HStrip({ children }: { children: React.ReactNode }) {
  const ref = useRef<HTMLDivElement | null>(null);
  useEffect(() => {
    const el = ref.current;
    if (!el) return;
    const onWheel = (event: WheelEvent) => {
      if (event.deltaY === 0 || el.scrollWidth <= el.clientWidth) return;
      event.preventDefault();
      el.scrollLeft += event.deltaY;
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  }, []);
  return (
    <div ref={ref} className="pdetail-ingrid">
      {children}
    </div>
  );
}

function SegmentInputs({ segmentId, ops }: { segmentId: string; ops: DetailWindowOps }) {
  const { t } = useTranslation();
  // 移除确认（用户定案「删除要有确定选项」）：确认框 portal body z1000
  // 压过详情窗与全部二级浮层，确认后才真正调 removeLink。
  const [removeAsk, setRemoveAsk] = useState<{ message: string; run(): void } | null>(null);
  const rows = ops.nodeLinks.filter((l) => l.to_segment === segmentId);
  const pends = ops.pendingLinks.filter((l) => l.toSegmentId === segmentId);
  const ports: Array<{ id: string; label: string; color: string }> = [
    { id: "character", label: t("project.canvas.typeCharacter"), color: "#f472b6" },
    { id: "location", label: t("project.canvas.typeLocation"), color: "#34d399" },
    { id: "prop", label: t("project.canvas.typeProp"), color: "#fbbf24" },
    { id: "prompt", label: t("project.canvas.typePrompt"), color: "#22d3ee" },
    { id: "script", label: t("project.canvas.typeScript"), color: "#fb923c" },
    { id: "other", label: t("project.canvas.typeOther"), color: "#94a3b8" },
  ];
  const nameOf = (kind: string, id: string): string => {
    if (kind === "character") return ops.characters.find((c) => c.id === id)?.name ?? id;
    if (kind === "location") return ops.locations.find((l) => l.id === id)?.name ?? id;
    if (kind === "prop") return ops.props.find((p) => p.id === id)?.name ?? id;
    if (kind === "segment") return `#${ops.segments.findIndex((s) => s.id === id) + 1}`;
    if (kind === "shot") {
      const shot = ops.overview?.scenes.flatMap((s) => s.shots).find((item) => item.id === id);
      return shot?.description || id;
    }
    return id;
  };
  const pendingFromLabel = (fromKey: string): string => {
    if (fromKey.startsWith("eph:")) return t("project.detail.pendingPh");
    if (fromKey.startsWith("prompt:")) return t("project.canvas.typePrompt");
    if (fromKey.startsWith("script:")) return t("project.canvas.typeScript");
    return fromKey;
  };
  // 一图一卡展开（用户定案「一个[图]一个卡片，不要挤在一张卡里」）：
  // 单实体 = 全量图集逐张成卡（与实体窗参考图集对称，素材无上限不设
  // 帽）；组 = 逐成员逐张成卡（卡名=成员名）；无图实体 = 一张图标占位
  // 卡。组头计数与实际卡数一致。
  type InCard = {
    key: string;
    row: ProjectNodeLink;
    label: string;
    path: string;
    fileName: string | null;
    openable: boolean;
    isText: boolean;
  };
  const expandCards = (row: ProjectNodeLink): InCard[] => {
    const owner = row.owner_key ?? "";
    const isGroup = owner.startsWith("grp:");
    const resolved = isGroup
      ? (ops.overview?.node_links ?? []).filter((l) => l.owner_key === owner && l.to_segment === row.to_segment && l.to_port === row.to_port)
      : [row];
    // 概览未载/组线悬空：退化为认领行自身成卡，不吞卡。
    const members = resolved.length > 0 ? resolved : [row];
    return members.flatMap((m) => {
      const imgs = entityThumbPaths(m.from_kind, m.from_id, ops);
      const list = imgs.length > 0 ? imgs : [""];
      const label = nameOf(m.from_kind, m.from_id);
      return list.map((p, i) => ({
        key: `${m.id}-${i}`,
        row: m,
        label,
        path: p,
        fileName: list.length > 1 && p ? (p.split(/[\\/]/).pop() ?? null) : null,
        openable: ["character", "location", "prop", "segment", "shot"].includes(m.from_kind),
        isText: m.from_kind === "script",
      }));
    });
  };
  const openCardOf = (c: InCard) => () => {
    const k = c.row.from_kind;
    if (k === "character" || k === "location" || k === "prop") {
      const prefix = k === "character" ? "char" : k === "location" ? "loc" : "prop";
      ops.openDetail({ kind: "info", group: k as EntityPhKind, sourceKey: `${prefix}:${c.row.from_id}` });
    } else if (k === "segment" || k === "shot") {
      ops.openDetail({ kind: "segment", id: c.row.from_id });
    }
  };
  return (
    <>
      {ports.map((port) => {
        const portRows = rows.filter((l) => l.to_port === port.id);
        const portPends = pends.filter((l) => l.toPort === port.id);
        const cards = portRows.flatMap(expandCards);
        if (cards.length + portPends.length === 0) return null;
        return (
          <DetailSection key={port.id} label={port.label} count={cards.length + portPends.length} foldable defaultFold={false}>
            <div className="pdetail-dot" style={{ background: port.color }} />
            <HStrip>
              {cards.map((c) => (
                <div key={c.key} className={`pdetail-incard${c.openable ? " is-openable" : ""}`}>
                  <button
                    type="button"
                    className="pdetail-incard-view"
                    onClick={c.openable ? openCardOf(c) : undefined}
                    aria-label={c.label}
                  >
                    {c.path ? (
                      <>
                        <ResourceFileImage path={joinLibraryPath(ops.libraryRoot, c.path)} alt="" className="pdetail-incard-ghost" />
                        <ResourceFileImage path={joinLibraryPath(ops.libraryRoot, c.path)} alt="" className="pdetail-incard-img" />
                      </>
                    ) : (
                      <span className="pdetail-incard-fallback">{c.isText ? Icons.file : Icons.image}</span>
                    )}
                  </button>
                  <div className="pdetail-incard-meta">
                    <b className="pdetail-incard-name" title={c.label}>
                      {c.label}
                    </b>
                    {c.fileName && <small className="pdetail-incard-members">{c.fileName}</small>}
                  </div>
                  {/* 移除键：右上角悬浮小图标（hover 显形），点击先确认；
                      同实体多卡共享一条认领线，任一卡移除即整线断。 */}
                  <button
                    type="button"
                    className="pdetail-incard-x"
                    title={t("project.detail.remove")}
                    aria-label={t("project.detail.remove")}
                    onClick={() =>
                      setRemoveAsk({
                        message: t("project.detail.segRemoveConfirm", { name: c.label }),
                        run: () => ops.removeLink({ pending: false, fromKey: c.row.from_id, toSegment: segmentId, toPort: c.row.to_port, ownerKey: c.row.owner_key ?? "", rowId: c.row.id }),
                      })
                    }
                  >
                    {Icons.close}
                  </button>
                </div>
              ))}
              {portPends.map((p) => {
                const pendLabel = pendingFromLabel(p.fromKey);
                return (
                  <div key={`pend-${p.fromKey}`} className="pdetail-incard is-pending">
                    <span className="pdetail-incard-view is-static">
                      <span className="pdetail-incard-fallback">{Icons.image}</span>
                    </span>
                    <div className="pdetail-incard-meta">
                      <b className="pdetail-incard-name">{pendLabel}</b>
                    </div>
                    <button
                      type="button"
                      className="pdetail-incard-x"
                      title={t("project.detail.remove")}
                      aria-label={t("project.detail.remove")}
                      onClick={() =>
                        setRemoveAsk({
                          message: t("project.detail.segRemoveConfirm", { name: pendLabel }),
                          run: () => ops.removeLink({ pending: true, fromKey: p.fromKey, toSegment: segmentId, toPort: p.toPort, ownerKey: "" }),
                        })
                      }
                    >
                      {Icons.close}
                    </button>
                  </div>
                );
              })}
            </HStrip>
          </DetailSection>
        );
      })}
      {/* 移除确认框：顶层 portal（z1000），确认后才执行 removeAsk.run。 */}
      {removeAsk && (
        <ConfirmDialog message={removeAsk.message} onConfirm={removeAsk.run} onCancel={() => setRemoveAsk(null)} />
      )}
    </>
  );
}

/** 批量挂靠浮层：三库 tab + 复选行 + 确认（逐条 linkNode）。 */
function AttachPicker({ segmentId, ops, onClose }: { segmentId: string; ops: DetailWindowOps; onClose(): void }) {
  const { t } = useTranslation();
  const [tab, setTab] = useState<EntityPhKind>("character");
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const list = tab === "character" ? ops.characters : tab === "location" ? ops.locations : ops.props;
  const toggle = (id: string) => {
    setPicked((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };
  return (
    <div className="pdetail-attach">
      <div className="pdetail-attach-tabs">
        {(["character", "location", "prop"] as EntityPhKind[]).map((k) => (
          <button key={k} type="button" className={tab === k ? "is-active" : ""} onClick={() => { setTab(k); setPicked(new Set()); }}>
            {t(k === "character" ? "project.canvas.typeCharacter" : k === "location" ? "project.canvas.typeLocation" : "project.canvas.typeProp")}
          </button>
        ))}
      </div>
      <div className="pdetail-attach-list">
        {list.map((e) => (
          <label key={e.id} className="pdetail-attach-row">
            <input type="checkbox" checked={picked.has(e.id)} onChange={() => toggle(e.id)} />
            <span className="selection-checkbox" aria-hidden="true" />
            <span>{e.name}</span>
          </label>
        ))}
        {list.length === 0 && <div className="pdetail-empty">{t("project.detail.empty")}</div>}
      </div>
      <div className="pdetail-attach-ops">
        <button type="button" onClick={onClose}>{t("common.cancel")}</button>
        <button
          type="button"
          className="is-primary"
          disabled={picked.size === 0}
          onClick={() => {
            ops.attachEntities(segmentId, tab, Array.from(picked).map((id) => ({ kind: tab, id })));
            onClose();
          }}
        >
          {t("project.detail.attachN", { n: picked.size })}
        </button>
      </div>
    </div>
  );
}

/** 可点击的视频产出预览（片段/成片详情共用）：封面 contain 完整显示，
 *  点击开灯箱播放器（portal document.body，Esc/遮罩关闭）——详情窗里
 *  不再只能看封面（用户定案「双击进片段后，点击视频播放观看」）。 */
export function ClickableVideoOutput({ path, version, name }: { path: string; version?: string; name: string }) {
  const [preview, setPreview] = useState<MediaRefPreview | null>(null);
  const open = () => setPreview({ kind: "video", path, name });
  return (
    <>
      <div
        className="pdetail-output is-clickable"
        role="button"
        tabIndex={0}
        aria-label={name}
        onClick={open}
        onKeyDown={(event) => {
          if (event.key === "Enter" || event.key === " ") {
            event.preventDefault();
            open();
          }
        }}
      >
        <ResourceVideoPoster path={path} version={version} fallbackLabel={name} />
        <span className="pdetail-output-name">{name}</span>
      </div>
      <MediaRefLightbox preview={preview} onClose={() => setPreview(null)} />
    </>
  );
}

/** 片段详情体：产出常显第一屏 + 输入按口分组 + 批量挂靠（动作区钉底）。 */
export function SegmentDetail({ segmentId, ops }: { segmentId: string; ops: DetailWindowOps }) {
  const { t } = useTranslation();
  const index = ops.segments.findIndex((s) => s.id === segmentId);
  const segment = ops.segments[index];
  const [attachOpen, setAttachOpen] = useState(false);
  if (!segment) return null;
  return (
    <DetailWindow
      title={<><span className="pdetail-kind-label">{t("project.canvas.segName")}</span> · {segment.note || `#${index + 1}`}</>}
      accent="#a78bfa"
      onClose={ops.onClose}
      back={ops.backTarget ? { onBack: ops.goBack } : undefined}
      foot={(
        <>
          <button type="button" className="pdetail-foot-btn" onClick={() => ops.openOutputPick(segmentId)}>
            {t(segment.asset ? "project.detail.outputReplace" : "project.detail.outputPick")}
          </button>
          <button type="button" className="pdetail-foot-btn" onClick={() => setAttachOpen(true)}>
            {t("project.detail.attachPick")}
          </button>
        </>
      )}
    >
      <DetailSection label={t("project.detail.output")} count={segment.asset ? "" : t("project.detail.outputEmpty")}>
        {segment.asset ? (
          <ClickableVideoOutput
            path={joinLibraryPath(ops.libraryRoot, segment.asset.file_path)}
            version={segment.asset.updated_at}
            name={segment.asset.name || segment.asset.file_path}
          />
        ) : (
          <div className="pdetail-empty">{Icons.link}{t("project.detail.segOutputEmpty")}</div>
        )}
      </DetailSection>
      <DetailSection label={t("project.detail.inputs")}>
        <div className="pdetail-inputs">
          <SegmentInputs segmentId={segmentId} ops={ops} />
        </div>
      </DetailSection>
      {attachOpen && <AttachPicker segmentId={segmentId} ops={ops} onClose={() => setAttachOpen(false)} />}
    </DetailWindow>
  );
}
