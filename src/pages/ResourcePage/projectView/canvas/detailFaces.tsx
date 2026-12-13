// 形象卡组（自 DetailWindow.tsx 拆出，方案 A「一张图片对应一份数据」）：
// FaceCard 一图一卡（跟随/独立白卡胶囊切换 + 本地镜像失焦提交）、音色
// 行、实体级默认区——三个纯展示组件，装配（卡列表工厂/每实体分组/库条
// 目加入）在 detailEntity.tsx 与 detailEntityData.ts。
import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import type { ImageBinding } from "../../../../stores/projectStore";
import { joinLibraryPath } from "../../../../domain/projectView";
import { ResourceImage } from "../../../../components/ResourceMedia";
import type { EntityPhKind } from "./types";
import { MediaPlayback } from "../../../../components/MediaPlayback";

/** 音频文件名（相对路径取尾段）。 */
const voiceLabel = (path: string) => path.split(/[\\/]/).pop() ?? path;
/** 形象卡（方案 A，用户定案「一张图片对应一份数据」）：一图一卡，图与
 *  该形象的数据同框——角色=音色/人设/提示词；场景=时段/描述/提示词；
 *  道具=描述/提示词。跟随默认时字段镜像默认值且不可编辑；「跟随/独立」
 *  白卡胶囊切换（用户指定样式）打开即预填默认、逐字段编辑（落库整体覆
 *  写 image_bindings，空字段=跟随默认）；音色行操作指向当前生效目标：
 *  跟随→实体级 setVoice，独立→绑定条目。图区=定框 16:10 + 保比例
 *  contain + 上下虚影（用户定案「窗口里规矩框，比例不裁」）。编辑本地
 *  镜像 + 失焦提交（防光标跳、防逐键落库）。 */
export function FaceCard({ path, group, isAvatar, isMain, binding, defProfile, entityName, removable, libraryRoot, onSetAvatar, onRemove, onCommit, onPickVoiceFace, onClearVoiceFace, nodeRemove, refNodes, alsoIn }: {
  path: string;
  group: EntityPhKind;
  isAvatar: boolean;
  /** 兜底主图卡（场景/道具 ref_path 恒兜底显示）：标「已是主图」，与头
   *  像卡同规不提供移出（实测 P3-1 移出可点但无效误导）。 */
  isMain?: boolean;
  /** null = 跟随默认（无绑定条目）。 */
  binding: ImageBinding | null;
  defProfile: { voice_path: string; bio: string; prompt: string; time_hint: string };
  /** 实体名（跟随默认时形象名称镜像它）。 */
  entityName: string;
  removable: boolean;
  libraryRoot: string;
  onSetAvatar(): void;
  onRemove(): void;
  /** 节点级移出（当前视角专用）：从本节点选用集合去掉这张，不动库。
   *  头像卡不传（恒兜底显示，不提供移出）。 */
  nodeRemove?: () => void;
  /** 提交该形象的绑定：null = 移除条目回到跟随默认。 */
  onCommit(next: ImageBinding | null): void;
  /** 音色更换（跟随→写实体级；独立→写绑定条目）。 */
  onPickVoiceFace(): void;
  /** 音色清除（跟随→清实体级；独立→清绑定条目）。 */
  onClearVoiceFace(): void;
  /** 引用节点标注（全部视角）：本集挂载此图的节点数与可读名清单。 */
  refNodes?: { count: number; list: string };
  /** 跨实体归属标注（全部视角）：除归并组外还有哪些实体的列表含此图。 */
  alsoIn?: { names: string };
}) {
  const { t } = useTranslation();
  const ind = !!binding;
  const dn = entityName;
  const dv = defProfile.voice_path;
  const db = defProfile.bio;
  const dp = defProfile.prompt;
  const dt = defProfile.time_hint;
  const bn = binding?.name ?? "";
  const bv = binding?.voice_path ?? "";
  const bb = binding?.bio ?? "";
  const bp = binding?.prompt ?? "";
  const bt = binding?.time_hint ?? "";
  // 本地镜像：输入中不回写（防光标跳），失焦才提交。
  const [nameText, setNameText] = useState(ind ? bn : dn);
  const [voiceText, setVoiceText] = useState(ind ? bv : dv);
  const [bioText, setBioText] = useState(ind ? bb : db);
  const [promptText, setPromptText] = useState(ind ? bp : dp);
  const [timeText, setTimeText] = useState(ind ? bt : dt);
  useEffect(() => {
    setNameText(ind ? bn : dn);
    setVoiceText(ind ? bv : dv);
    setBioText(ind ? bb : db);
    setPromptText(ind ? bp : dp);
    setTimeText(ind ? bt : dt);
  }, [path, ind, bn, bv, bb, bp, bt, dn, dv, db, dp, dt]);
  const fileName = path.split(/[\\/]/).pop() ?? path;
  const commitFields = () => {
    if (binding) onCommit({ path, name: nameText, voice_path: voiceText, bio: bioText, prompt: promptText, time_hint: timeText });
  };
  const bioLabel = group === "character" ? t("project.detail.bioLabel") : t("project.detail.describeLabel");
  return (
    <div className={`pdetail-face${isAvatar ? " is-avatar" : ""}`}>
      <div className="pdetail-face-img">
        <ResourceImage path={joinLibraryPath(libraryRoot, path)} alt="" className="pdetail-face-ghost" />
        <ResourceImage path={joinLibraryPath(libraryRoot, path)} alt={fileName} className="pdetail-face-picture" />
      </div>
      <div className="pdetail-face-main">
        <div className="pdetail-face-top">
          <b className="pdetail-face-name" title={fileName}>{fileName}</b>
          {isAvatar && <span className="pdetail-badge">{t("project.detail.avatarBadge")}</span>}
          {isMain && <span className="pdetail-badge">{t("project.detail.mainBadge")}</span>}
          {/* 引用节点徽标（全部视角，用户定案「标注好有哪些节点挂载它」）：
              计数入卡、明细悬浮，引用再多也不撑长列表。 */}
          {refNodes && (
            <span
              className="pdetail-badge pdetail-badge-refs"
              title={t("project.detail.mountBadgeTitle", { n: refNodes.count, list: refNodes.list })}
            >
              {t("project.detail.mountBadge", { n: refNodes.count })}
            </span>
          )}
          {alsoIn && (
            <span className="pdetail-badge" title={t("project.detail.alsoInTitle", { names: alsoIn.names })}>
              {t("project.detail.alsoIn", { names: alsoIn.names })}
            </span>
          )}
          {/* 跟随/独立：白卡胶囊两段切换（用户指定样式） */}
          <div className="pdetail-seg" role="group" aria-label={t("project.detail.independentToggle")}>
            <button
              type="button"
              className={`pdetail-seg-btn${ind ? "" : " is-active"}`}
              onClick={() => ind && onCommit(null)}
            >
              {t("project.detail.segFollow")}
            </button>
            <button
              type="button"
              className={`pdetail-seg-btn${ind ? " is-active" : ""}`}
              onClick={() => !ind && onCommit({ path, name: dn, voice_path: dv, bio: db, prompt: dp, time_hint: dt })}
            >
              {t("project.detail.segIndependent")}
            </button>
          </div>
        </div>
        <div className="pdetail-f">
          <span className="pdetail-f-label">{t("project.detail.nameLabel")}</span>
          <input
            className="pdetail-f-input"
            value={nameText}
            disabled={!ind}
            placeholder={ind ? t("project.detail.namePlaceholder") : t("project.detail.followHint")}
            onChange={(e) => setNameText(e.target.value)}
            onBlur={commitFields}
          />
        </div>
        {group === "character" && (
          <VoiceRow voicePath={ind ? voiceText : dv} onPick={onPickVoiceFace} onClear={onClearVoiceFace} />
        )}
        {group === "location" && (
          <div className="pdetail-f">
            <span className="pdetail-f-label">{t("project.detail.timeLabel")}</span>
            <input
              className="pdetail-f-input"
              value={timeText}
              disabled={!ind}
              placeholder={ind ? t("project.detail.timePlaceholder") : t("project.detail.followHint")}
              onChange={(e) => setTimeText(e.target.value)}
              onBlur={commitFields}
            />
          </div>
        )}
        <div className="pdetail-f">
          <span className="pdetail-f-label">{bioLabel}</span>
          <textarea
            rows={2}
            value={bioText}
            disabled={!ind}
            placeholder={ind ? t("project.detail.bioPlaceholder") : t("project.detail.followHint")}
            onChange={(e) => setBioText(e.target.value)}
            onBlur={commitFields}
          />
        </div>
        <div className="pdetail-f">
          <span className="pdetail-f-label">{t("project.detail.promptLabel")}</span>
          <textarea
            rows={2}
            value={promptText}
            disabled={!ind}
            placeholder={ind ? t("project.detail.promptPlaceholder") : t("project.detail.followHint")}
            onChange={(e) => setPromptText(e.target.value)}
            onBlur={commitFields}
          />
        </div>
        <div className="pdetail-face-foot">
          {group === "character" && (isAvatar ? (
            <button type="button" className="pdetail-voice-act" disabled>{t("project.detail.wasAvatar")}</button>
          ) : (
            <button type="button" className="pdetail-voice-act" onClick={onSetAvatar}>{t("project.detail.setAvatar")}</button>
          ))}
          {nodeRemove && (
            <button type="button" className="pdetail-voice-act is-danger" onClick={nodeRemove}>{t("project.detail.removeFromNode")}</button>
          )}
          {removable && (
            <button type="button" className="pdetail-voice-act is-danger" onClick={onRemove}>{t("project.detail.refRemove")}</button>
          )}
        </div>
      </div>
    </div>
  );
}

/** 音色行（仅角色）：共享媒体播放件 + 文件名 + 更换/清除。
 *  更换走 canvas_pick_media_file（与画布加载节点同一取媒通道）。 */
export function VoiceRow({ voicePath, onPick, onClear }: {
  voicePath: string;
  onPick(): void;
  onClear(): void;
}) {
  const { t } = useTranslation();
  if (!voicePath) {
    return (
      <div className="pdetail-voice pdetail-voice-empty">
        <span className="pdetail-voice-name">{t("project.detail.voiceEmpty")}</span>
        <button type="button" className="pdetail-voice-act" onClick={onPick}>{t("project.detail.voicePick")}</button>
      </div>
    );
  }
  return (
    <div className="pdetail-voice">
      <MediaPlayback kind="audio" path={voicePath} />
      <span className="pdetail-voice-name">{voiceLabel(voicePath)}</span>
      <button type="button" className="pdetail-voice-act" onClick={onPick}>{t("project.detail.voicePick")}</button>
      <button type="button" className="pdetail-voice-act is-danger" onClick={onClear}>{t("common.delete")}</button>
    </div>
  );
}

/** 默认区人设/提示词（实体级列编辑，方案 A 的兜底值）：本地镜像 + 失焦
 *  提交（saveProfile 保留各自其它字段落库）。bioLabel 由调用方按实体类
 *  传入（角色=人设、场景/道具=描述——实测 P3-2 场景窗误用角色文案）。 */
export function DefaultProfileFields({ initialBio, initialPrompt, bioLabel, onCommit }: {
  initialBio: string;
  initialPrompt: string;
  bioLabel: string;
  onCommit(bio: string, prompt: string): void;
}) {
  const { t } = useTranslation();
  const [bio, setBio] = useState(initialBio);
  const [prompt, setPrompt] = useState(initialPrompt);
  useEffect(() => {
    setBio(initialBio);
    setPrompt(initialPrompt);
  }, [initialBio, initialPrompt]);
  return (
    <div className="pdetail-default">
      <div className="pdetail-f">
        <span className="pdetail-f-label">{bioLabel}</span>
        <textarea
          rows={2}
          value={bio}
          placeholder={t("project.detail.bioPlaceholder")}
          onChange={(e) => setBio(e.target.value)}
          onBlur={() => {
            if (bio !== initialBio) onCommit(bio, prompt);
          }}
        />
      </div>
      <div className="pdetail-f">
        <span className="pdetail-f-label">{t("project.detail.promptLabel")}</span>
        <textarea
          rows={2}
          value={prompt}
          placeholder={t("project.detail.promptPlaceholder")}
          onChange={(e) => setPrompt(e.target.value)}
          onBlur={() => {
            if (prompt !== initialPrompt) onCommit(bio, prompt);
          }}
        />
      </div>
    </div>
  );
}
