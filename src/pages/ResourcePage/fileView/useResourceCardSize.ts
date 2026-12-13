// 卡片大小滑块的本地即时值：拖动实时重排列表，防抖 400ms 后持久化到设置
// 表（自 ResourcePage/index 拆出）。卸载清掉未落盘的计时器，避免卸载后
// 仍写设置。
import { useCallback, useEffect, useRef, useState } from "react";

export function useResourceCardSize(
  resourceCardSize: number,
  setResourceCardSize: (size: number) => void | Promise<void>,
) {
  const [cardSizeDraft, setCardSizeDraft] = useState<number | null>(null);
  const cardSize = cardSizeDraft ?? resourceCardSize;
  const cardSizeSaveTimerRef = useRef<number | null>(null);
  const handleCardSizeChange = useCallback(
    (size: number) => {
      setCardSizeDraft(size);
      if (cardSizeSaveTimerRef.current !== null) window.clearTimeout(cardSizeSaveTimerRef.current);
      cardSizeSaveTimerRef.current = window.setTimeout(() => {
        cardSizeSaveTimerRef.current = null;
        void setResourceCardSize(size);
      }, 400);
    },
    [setResourceCardSize],
  );
  useEffect(
    () => () => {
      if (cardSizeSaveTimerRef.current !== null) window.clearTimeout(cardSizeSaveTimerRef.current);
    },
    [],
  );
  return { cardSize, handleCardSizeChange };
}
