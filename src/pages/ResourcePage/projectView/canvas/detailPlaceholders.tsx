// 占位与产出详情分片（自 DetailWindow.tsx 拆出）：空白占位「双击永远先
// 进窗」——实体占位从窗里弹库面板装入；剧本窗（主剧本/画布纸片）带内容
// 预览与 AI 润色/续写面板；成片海报预览；提示词纸片全文只读。
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { invoke } from "@tauri-apps/api/core";
import { Icons } from "../../../../components/Icons";
import { AiTextPanel } from "../../../../components/AiTextPanel";
import { SCRIPT_TEXT_PRESETS } from "../../../../components/AiTextPanel/presets";
import type { AiTextApplyMode } from "../../../../components/AiTextPanel/types";
import { joinLibraryPath } from "../../../../domain/projectView";
import { readResourceTextPreview } from "../../../../domain/mediaAssets";
import type { EntityPhKind } from "./types";
import ProjectLibraryPanel from "../ProjectLibraryPanel";
import type { DetailWindowOps } from "./detailTypes";
import { DetailSection, DetailWindow } from "./detailShell";
import { ClickableVideoOutput } from "./detailSegment";

/** 空白占位详情（用户定案「双击永远先进窗，库选择框从窗里按钮弹出」）：
 *  空态 + 钉底「从库中装入」按钮 → 弹标准库面板挑条目 → 装入后由 Shell
 *  把本窗切换成该实体的详情窗（当前视角），后续操作与已装节点一致。 */
export function EntityPhDetail({ id, group, ops }: { id: string; group: EntityPhKind; ops: DetailWindowOps }) {
  const { t } = useTranslation();
  const [pickerOpen, setPickerOpen] = useState(false);
  const kindLabel = t(
    group === "character" ? "project.canvas.typeCharacter"
      : group === "location" ? "project.canvas.typeLocation"
        : "project.canvas.typeProp",
  );
  return (
    <DetailWindow title={<><span className="pdetail-kind-label">{kindLabel}</span> · {t("project.canvas.ephTitle")}</>} accent="#94a3b8" onClose={ops.onClose}
      back={ops.backTarget ? { onBack: ops.goBack } : undefined}
      foot={(
        <button type="button" className="pdetail-foot-btn" onClick={() => setPickerOpen(true)}>
          {t("project.detail.loadEntity")}
        </button>
      )}
    >
      <div className="pdetail-empty">{Icons.link}{t("project.detail.ephEmptyHint", { kind: kindLabel })}</div>
      {pickerOpen && (
        <ProjectLibraryPanel
          kind={group === "character" ? "characters" : group === "location" ? "locations" : "props"}
          mode="pick"
          pickTitle={t("project.detail.loadEntity")}
          onClose={() => setPickerOpen(false)}
          onPick={(eid) => {
            // 挑完即装入：Shell 装入完成后会把本窗切换成该实体的详情窗。
            ops.loadEntity(id, group, eid);
          }}
        />
      )}
    </DetailWindow>
  );
}
/** 剧本详情体（主剧本 key="script" / 画布剧本纸片 script:<phid>）：已挂接
 *  = 文件名 + 头部内容预览（readResourceTextPreview 与纸片同源）；未挂接 =
 *  空态。动作区钉底「挂接/更换剧本」开文件选择浮层（详情窗保持打开）。 */
export function ScriptPhDetail({ phKey, ops }: { phKey: string; ops: DetailWindowOps }) {
  const { t } = useTranslation();
  const isMain = phKey === "script";
  const path = isMain
    ? (ops.overview?.episode.script_path ?? "")
    : (ops.scriptPhs.find((ph) => `script:${ph.id}` === phKey)?.path ?? "");
  const fileName = path.split(/[\\/]/).pop() ?? "";
  const [preview, setPreview] = useState<string | null>(null);
  // AI 润色/续写面板开关（foot 的「AI 剧本」按钮，主剧本与画布纸片共用）。
  const [aiOpen, setAiOpen] = useState(false);
  useEffect(() => {
    if (!path) {
      setPreview(null);
      return;
    }
    let cancelled = false;
    setPreview(null);
    readResourceTextPreview(joinLibraryPath(ops.libraryRoot, path))
      .then((result) => {
        if (!cancelled) setPreview(result.content);
      })
      .catch(() => {
        if (!cancelled) setPreview("");
      });
    return () => {
      cancelled = true;
    };
  }, [path, ops.libraryRoot]);
  return (
    <DetailWindow
      title={<><span className="pdetail-kind-label">{t("project.detail.scriptKind")}</span> · {isMain ? t("project.detail.scriptMain") : fileName || t("project.detail.scriptNotLinked")}</>}
      accent="#fb923c"
      onClose={ops.onClose}
      back={ops.backTarget ? { onBack: ops.goBack } : undefined}
      foot={(
        <>
          <button type="button" className="pdetail-foot-btn" onClick={() => ops.openScriptPick(phKey)}>
            {path ? t("project.detail.scriptChange") : t("project.canvas.linkScript")}
          </button>
          {path && (
            <button type="button" className="pdetail-foot-btn" onClick={() => setAiOpen(true)}>
              {t("aiText.scriptButton")}
            </button>
          )}
        </>
      )}
    >
      {path ? (
        <>
          <DetailSection label={t("project.detail.scriptFile")}>
            <p className="pdetail-text pdetail-text-strong">{fileName || path}</p>
          </DetailSection>
          <DetailSection label={t("project.detail.scriptPreview")}>
            <p className="pdetail-text pdetail-text-prompt">{preview === null ? "…" : preview || t("project.detail.empty")}</p>
          </DetailSection>
        </>
      ) : (
        <DetailSection label={t("project.detail.scriptFile")}>
          <div className="pdetail-empty">{Icons.file}{t("project.detail.scriptEmptyHint")}</div>
        </DetailSection>
      )}
      {/* AI 润色/续写（2026-12-04）：源文取详情预览（1MB 截断口径，剧本
          远达不到）；写回经 write_resource_text_content——带路径无记录 id，
          归一写盘照常，版本记录挂不到 record（脚本挂接链路本无记录句柄），
          外部修改感知走文件监听。 */}
      <AiTextPanel
        open={aiOpen}
        onClose={() => setAiOpen(false)}
        title={t("aiText.panelScript")}
        sourceText={preview ?? ""}
        presets={SCRIPT_TEXT_PRESETS}
        prefKey="script-paper"
        onApply={(text: string, mode: AiTextApplyMode) => {
          const current = preview ?? "";
          const next = mode === "replace" ? text : `${current}${current ? "\n" : ""}${text}`;
          void invoke<{ content: string }>("write_resource_text_content", {
            path: joinLibraryPath(ops.libraryRoot, path),
            content: next,
            id: null,
          })
            .then((saved) => setPreview(saved.content))
            .catch((e) => console.error("AI 写回剧本失败:", e));
        }}
      />
    </DetailWindow>
  );
}

/** 成片详情体（成片卡双击）：output_asset_id 定位资产，视频海报预览 +
 *  文件名；未产出=空态。 */
export function OutputDetail({ ops }: { ops: DetailWindowOps }) {
  const { t } = useTranslation();
  const overview = ops.overview;
  const outputId = overview?.episode.output_asset_id ?? "";
  const asset = outputId
    ? overview?.loose_assets.find((a) => a.id === outputId)
      ?? overview?.scenes.flatMap((s) => s.shots).flatMap((sh) => sh.assets).find((a) => a.id === outputId)
    : undefined;
  return (
    <DetailWindow
      title={<><span className="pdetail-kind-label">{t("project.detail.outputKind")}</span>{asset ? <> · {asset.name || asset.file_path}</> : null}</>}
      accent="#c084fc"
      onClose={ops.onClose}
      back={ops.backTarget ? { onBack: ops.goBack } : undefined}
    >
      <DetailSection label={t("project.detail.output")} count={asset ? "" : t("project.detail.outputEmpty")}>
        {asset ? (
          <ClickableVideoOutput
            path={joinLibraryPath(ops.libraryRoot, asset.file_path)}
            version={asset.updated_at}
            name={asset.name || asset.file_path}
          />
        ) : (
          <div className="pdetail-empty">{Icons.clapperboard}{t("project.detail.outputEmptyHint")}</div>
        )}
      </DetailSection>
    </DetailWindow>
  );
}

/** 提示词纸片详情：挂接的提示词标题 + 全文只读（纸片节点小窗看不全），
 *  空纸片=空态。动作区钉底「选择/更换提示词」开提示词库选浮层（详情窗
 *  保持打开，浮层叠加在其上）。 */
export function PromptPhDetail({ id, ops }: { id: string; ops: DetailWindowOps }) {
  const { t } = useTranslation();
  const ph = ops.promptPhs.find((item) => item.id === id);
  const prompt = ph ? ops.prompts.find((item) => item.id === ph.promptId) : undefined;
  return (
    <DetailWindow
      title={<><span className="pdetail-kind-label">{t("project.detail.promptKind")}</span> · {prompt?.title ?? t("project.canvas.promptEmpty")}</>}
      accent="#22d3ee"
      onClose={ops.onClose}
      back={ops.backTarget ? { onBack: ops.goBack } : undefined}
      foot={(
        <button type="button" className="pdetail-foot-btn" onClick={() => ops.openPromptPick(`prompt:${id}`)}>
          {prompt ? t("project.detail.promptChange") : t("project.canvas.promptPickTitle")}
        </button>
      )}
    >
      {prompt ? (
        <>
          <DetailSection label={t("project.detail.promptTitleLabel")}>
            <p className="pdetail-text">{prompt.title}</p>
          </DetailSection>
          <DetailSection label={t("project.detail.promptContentLabel")}>
            <p className="pdetail-text pdetail-text-prompt">{prompt.content || t("project.detail.empty")}</p>
          </DetailSection>
        </>
      ) : (
        <DetailSection label={t("project.detail.promptContentLabel")}>
          <div className="pdetail-empty">{Icons.link}{t("project.detail.promptEmptyHint")}</div>
        </DetailSection>
      )}
    </DetailWindow>
  );
}
