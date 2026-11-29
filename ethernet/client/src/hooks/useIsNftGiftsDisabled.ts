import { useEffect, useState } from '../lib/teact/teact';
import { getIsNftGiftsDisabled, subscribeGhostStorage } from '../util/ghostMode';

export default function useIsNftGiftsDisabled(): boolean {
  const [isDisabled, setIsDisabled] = useState(getIsNftGiftsDisabled);

  useEffect(() => {
    setIsDisabled(getIsNftGiftsDisabled());
    return subscribeGhostStorage((storage) => {
      setIsDisabled(Boolean(storage.global?.disableNftGifts));
    });
  }, []);

  return isDisabled;
}
