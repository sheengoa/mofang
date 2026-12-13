// 手机上传二维码面板本体（usePhoneUpload 的弹层与「手机上传」分组空态卡
// 共用）。compact 档给空态卡：无独立说明行，说明文案走分组语境标题。
// 单独成文件是 fast-refresh 约束（组件文件只出组件）。
import { useTranslation } from "react-i18next";
import { Icons } from "../../../components/Icons";

export function PhoneUploadPanel(props: {
  enabled: boolean;
  hasUrl: boolean;
  qrUrl: string;
  url: string;
  copied: boolean;
  enabling: boolean;
  error: string | null;
  onEnable: () => void;
  onRegenerate: () => void;
  onCopy: () => void;
  compact: boolean;
}) {
  const { t } = useTranslation();
  return (
    <>
      {!props.enabled && (
        <div className="resource-phone-off">
          <p>{t("resources.phoneUploadDisabledNote")}</p>
          <button type="button" className="resource-secondary-button" onClick={props.onEnable} disabled={props.enabling}>
            {Icons.scan}
            <span>{props.enabling ? t("resources.phoneUploadEnabling") : t("resources.phoneUploadEnable")}</span>
          </button>
        </div>
      )}
      {props.enabled && !props.hasUrl && (
        <p className="resource-phone-note">{t("resources.phoneUploadUnavailable")}</p>
      )}
      {props.enabled && props.hasUrl && (
        <>
          <div className="resource-phone-qr-row">
            {props.qrUrl ? (
              <div className="resource-phone-qr">
                <img src={props.qrUrl} alt={t("resources.phoneUploadQrAlt")} />
              </div>
            ) : (
              <div className="resource-phone-qr resource-phone-qr-empty">{t("resources.phoneUploadUnavailable")}</div>
            )}
            <div className="resource-phone-side">
              <code className="resource-phone-url" title={props.url}>{props.url}</code>
              <div className="resource-phone-actions">
                <button type="button" className="resource-secondary-button" onClick={props.onCopy}>
                  {props.copied ? t("common.copied") : t("common.copy")}
                </button>
                <button type="button" className="resource-secondary-button" onClick={props.onRegenerate}>
                  {t("resources.phoneUploadRegenerate")}
                </button>
              </div>
            </div>
          </div>
          {!props.compact && <p className="resource-phone-note">{t("resources.phoneUploadHint")}</p>}
        </>
      )}
      {props.error && (
        <div className="ui-error" role="alert">
          {props.error}
        </div>
      )}
    </>
  );
}
