// 最小 chrome.* 声明：只覆盖扩展实际用到的 API 面。不引 @types/chrome——
// 本机/CI 工具链不新增依赖；签名按官方类型精简，宽松处（any）集中注释。

declare namespace chrome.storage {
  namespace local {
    function get(keys: string | string[] | null): Promise<Record<string, unknown>>;
    function set(items: Record<string, unknown>): Promise<void>;
  }
}

declare namespace chrome.runtime {
  interface MessageSender {
    tab?: { id?: number; url?: string; title?: string };
  }
  function sendMessage(message: unknown): Promise<unknown>;
  function openOptionsPage(): Promise<void>;
  namespace onInstalled {
    function addListener(listener: (details: { reason: string }) => void): void;
  }
  namespace onMessage {
    function addListener(
      listener: (
        message: unknown,
        sender: MessageSender,
        sendResponse: (response: unknown) => void,
      ) => boolean | void,
    ): void;
  }
}

declare namespace chrome.contextMenus {
  interface CreateProperties {
    id: string;
    title: string;
    contexts: string[];
  }
  interface OnClickData {
    menuItemId: string;
    selectionText?: string;
    linkUrl?: string;
    srcUrl?: string;
    pageUrl?: string;
  }
  function create(properties: CreateProperties): void;
  function removeAll(callback?: () => void): void;
  namespace onClicked {
    function addListener(
      listener: (info: OnClickData, tab?: { id?: number; url?: string; title?: string }) => void,
    ): void;
  }
}

declare namespace chrome.webRequest {
  interface WebRequestBodyDetails {
    tabId: number;
    url: string;
  }
  interface WebResponseDetails extends WebRequestBodyDetails {
    responseHeaders?: { name: string; value?: string }[];
  }
  namespace onResponseStarted {
    function addListener(
      listener: (details: WebRequestBodyDetails) => void,
      filter: { urls: string[]; types: string[] },
    ): void;
  }
  namespace onCompleted {
    function addListener(
      listener: (details: WebResponseDetails) => void,
      filter: { urls: string[]; types: string[] },
      extraInfoSpec?: string[],
    ): void;
  }
}

declare namespace chrome.tabs {
  namespace onRemoved {
    function addListener(listener: (tabId: number) => void): void;
  }
  function query(queryInfo: { active?: boolean; currentWindow?: boolean }): Promise<{ id?: number }[]>;
  function sendMessage(tabId: number, message: unknown): Promise<unknown>;
}

declare namespace chrome.i18n {
  /** 扩展内所有 UI 面向（_locales）统一走 getMessage；substitutions 对应
   * 消息模板的 $1/$2…。返回空串表示 key 缺失，由调用方落兜底文案。 */
  function getMessage(name: string, substitutions?: string | string[]): string;
  function getUILanguage(): string;
}
