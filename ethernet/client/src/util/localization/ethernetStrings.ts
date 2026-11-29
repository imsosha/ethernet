// Hermes / Ethernet mod strings — русская локализация мода (единый источник правды в ethernetLang.ts).
// Английский живёт в fallback.strings и ETHERNET_LANG_DICTIONARY.

import { ETHERNET_LANG_DICTIONARY } from '../ethernetLang';

const RU: Record<string, string> = Object.fromEntries(
  Object.entries(ETHERNET_LANG_DICTIONARY).map(([key, value]) => [key, value.ru]),
);

export default RU;
