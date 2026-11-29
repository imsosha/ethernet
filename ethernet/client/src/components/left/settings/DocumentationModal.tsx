import type { FC } from '../../../lib/teact/teact';
import { memo, useState, useCallback, useEffect } from '../../../lib/teact/teact';

import buildClassName from '../../../util/buildClassName';
import { getEthernetString } from '../../../util/ethernetLang';
import useLang from '../../../hooks/useLang';

import Modal from '../../ui/Modal';
import Button from '../../ui/Button';
import Icon from '../../common/icons/Icon';

import styles from './DocumentationModal.module.scss';

type OwnProps = {
  isOpen: boolean;
  onClose: () => void;
  initialTab?: 'themes' | 'plugins' | 'ai' | 'examples';
};

const DocumentationModal: FC<OwnProps> = ({
  isOpen,
  onClose,
  initialTab = 'themes',
}) => {
  const lang = useLang();
  const [activeTab, setActiveTab] = useState<'themes' | 'plugins' | 'ai' | 'examples'>(initialTab);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);

  useEffect(() => {
    if (isOpen && initialTab) {
      setActiveTab(initialTab);
    }
  }, [isOpen, initialTab]);

  const copyToClipboard = useCallback((text: string, key: string) => {
    navigator.clipboard?.writeText(text);
    setCopiedKey(key);
    setTimeout(() => {
      setCopiedKey(null);
    }, 2000);
  }, []);

  const handleCopyFullMarkdown = useCallback(() => {
    copyToClipboard(FULL_MARKDOWN_DOCS, 'full-md');
  }, [copyToClipboard]);

  return (
    <Modal
      isOpen={isOpen}
      onClose={onClose}
      title={getEthernetString(lang, 'EthernetDocsTitle')}
      hasCloseButton
      className={styles.modalRoot}
    >
      <div className={styles.root}>
        {/* TAB BAR */}
        <div className={styles.tabBar}>
          <button
            type="button"
            className={buildClassName(styles.tabBtn, activeTab === 'themes' && styles.active)}
            onClick={() => setActiveTab('themes')}
          >
            <Icon name="brush" className={styles.tabIcon} />
            <span>{getEthernetString(lang, 'EthernetTabThemes')}</span>
          </button>
          <button
            type="button"
            className={buildClassName(styles.tabBtn, activeTab === 'plugins' && styles.active)}
            onClick={() => setActiveTab('plugins')}
          >
            <Icon name="code" className={styles.tabIcon} />
            <span>{getEthernetString(lang, 'EthernetTabPlugins')}</span>
          </button>
          <button
            type="button"
            className={buildClassName(styles.tabBtn, activeTab === 'ai' && styles.active)}
            onClick={() => setActiveTab('ai')}
          >
            <Icon name="ai" className={styles.tabIcon} />
            <span>{getEthernetString(lang, 'EthernetTabAi')}</span>
          </button>
          <button
            type="button"
            className={buildClassName(styles.tabBtn, activeTab === 'examples' && styles.active)}
            onClick={() => setActiveTab('examples')}
          >
            <Icon name="article" className={styles.tabIcon} />
            <span>{getEthernetString(lang, 'EthernetTabExamples')}</span>
          </button>
        </div>

        {/* CONTENT BODY */}
        <div className={buildClassName(styles.contentBody, 'custom-scroll')}>
          {/* 1. ТЕМЫ (CSS) */}
          {activeTab === 'themes' && (
            <>
              <div className={styles.section}>
                <div className={styles.sectionTitle}>
                  <Icon name="brush" />
                  <span>Theme Engine v3 и Формат Тем</span>
                </div>
                <p className={styles.text}>
                  Темы в Ethernet v3 — это <code>.css</code> или пакеты <code>.eth</code> с переменными в <code>:root</code> и настройками в <strong>Theme Settings</strong>.
                  При переключении темы все флаги предыдущей темы (включая <code>--animations-disabled</code>, масштаб и блюр) сбрасываются автоматически, не перетекают между темами и сохраняются изолированно.
                </p>
              </div>

              <div className={styles.section}>
                <div className={styles.sectionTitle}>Актуальные CSS-переменные v3</div>
                <div className={styles.tableWrapper}>
                  <table className={styles.table}>
                    <thead>
                      <tr>
                        <th>Переменная</th>
                        <th>Описание</th>
                        <th>Пример</th>
                      </tr>
                    </thead>
                    <tbody>
                      <tr>
                        <td>--color-background</td>
                        <td>Основной фон панелей, окон и подложек цитат</td>
                        <td>#181818</td>
                      </tr>
                      <tr>
                        <td>--color-background-secondary</td>
                        <td>Вторичный фон, карточки, фон входящих сообщений</td>
                        <td>#1d1d1d</td>
                      </tr>
                      <tr>
                        <td>--color-background-own</td>
                        <td>Фон исходящих (своих) сообщений</td>
                        <td>#212021</td>
                      </tr>
                      <tr>
                        <td>--color-background-sidebar</td>
                        <td>Фон левой панели чатов</td>
                        <td>#181818</td>
                      </tr>
                      <tr>
                        <td>--color-chat-active</td>
                        <td>Фон выделенного чата в списке</td>
                        <td>#262627</td>
                      </tr>
                      <tr>
                        <td>--color-primary</td>
                        <td>Главный акцентный цвет (тогглы, бейджи, -shade/-tint)</td>
                        <td>#e65c98</td>
                      </tr>
                      <tr>
                        <td>--color-text / -secondary</td>
                        <td>Основной и вторичный цвет текста</td>
                        <td>#e7e7e7 / #b8b8b8</td>
                      </tr>
                      <tr>
                        <td>--color-links</td>
                        <td>Цвет ссылок и имён пользователей</td>
                        <td>#e2e2e2</td>
                      </tr>
                      <tr>
                        <td>--color-text-meta-colored / -meta-own</td>
                        <td>Галочки прочтения и время исходящих сообщений</td>
                        <td>#cccccc</td>
                      </tr>
                      <tr>
                        <td>--color-borders / -dividers</td>
                        <td>Контуры элементов и разделители</td>
                        <td>#2a2d34 / #24272e</td>
                      </tr>
                      <tr>
                        <td>--border-radius-ui / -topbar</td>
                        <td>Скругление карточек интерфейса и верхней шапки</td>
                        <td>16px / 24px</td>
                      </tr>
                      <tr>
                        <td>--border-radius-messages / -buttons / -input</td>
                        <td>Скругление пузырей, кнопок и поля ввода</td>
                        <td>16px / 12px / 24px</td>
                      </tr>
                      <tr>
                        <td>--border-radius-avatars</td>
                        <td>Скругление аватарок (50% = круг, 22% = сквиркл)</td>
                        <td>50%</td>
                      </tr>
                      <tr>
                        <td>--blur-strength / --blur-*</td>
                        <td>Сила блюра (px) и флаги зон (true / false)</td>
                        <td>20px / true</td>
                      </tr>
                      <tr>
                        <td>--animation-duration / --animation-curve</td>
                        <td>Скорость (ms) и 4 числа Безье без cubic-bezier()</td>
                        <td>90ms / 0.03, 0.97, 0.19, 0.99</td>
                      </tr>
                      <tr>
                        <td>--animations-disabled / --ethernet-disable-snap-effect</td>
                        <td>Отключение анимаций переходов / эффекта удаления</td>
                        <td>false / false</td>
                      </tr>
                      <tr>
                        <td>--ui-scale / --emoji-sidebar</td>
                        <td>Масштаб окна (75%–150%) и боковая панель эмодзи</td>
                        <td>100% / false</td>
                      </tr>
                      <tr>
                        <td>--profile-open-mode / --media-message-width</td>
                        <td>Профиль (shift/overlay) и ширина медиа (standard/wide/full)</td>
                        <td>shift / standard</td>
                      </tr>
                    </tbody>
                  </table>
                </div>
              </div>

              <div className={styles.section}>
                <div className={styles.sectionTitle}>Шаблон чистой CSS темы v3</div>
                <div className={styles.codeBlockWrapper}>
                  <div className={styles.codeHeader}>
                    <span>ethernet-v3-template.css</span>
                    <button
                      type="button"
                      className={styles.copyBtn}
                      onClick={() => copyToClipboard(THEME_TEMPLATE_CODE, 'theme-tpl')}
                    >
                      <Icon name="copy" />
                      <span>{copiedKey === 'theme-tpl' ? getEthernetString(lang, 'EthernetCopied') : 'Копировать'}</span>
                    </button>
                  </div>
                  <pre className={styles.codeBlock}>{THEME_TEMPLATE_CODE}</pre>
                </div>
              </div>

              <div className={styles.section}>
                <div className={styles.sectionTitle}>Универсальный формат пакетов (.eth) и обои</div>
                <p className={styles.text}>
                  Формат <code>.eth</code> (<code>format: "ethernet-v1"</code>) упаковывает CSS, параметры <code>mod</code>, видео/фото-обои и зависимые плагины (<code>plugins: [...]</code>):
                </p>
                <ul className={styles.list}>
                  <li><strong>Метаданные в CSS:</strong> поддерживаются <code>@name</code>, <code>@author</code>, <code>@version</code>, <code>@description</code>, <code>@colorScheme dark|light</code>, <code>@icon &lt;svg ...&gt;</code> и <code>@wallpaper</code>.</li>
                  <li><strong>Живые обои:</strong> <code>MP4</code>, <code>WebM</code> (аппаратный цикл без звука), <code>PNG/JPG/WebP/GIF</code> и сплошные градиенты.</li>
                  <li><strong>Умный роутинг:</strong> при импорте <code>.eth</code> тема разворачивается в <code>themes/</code>, а плагины — в <code>plugins/</code> с бейджем темы.</li>
                </ul>
              </div>
            </>
          )}

          {/* 2. ПЛАГИНЫ (JS) */}
          {activeTab === 'plugins' && (
            <>
              <div className={styles.section}>
                <div className={styles.sectionTitle}>
                  <Icon name="code" />
                  <span>Изолированная Песочница и Права (@permissions)</span>
                </div>
                <p className={styles.text}>
                  Плагины запускаются в изолированном <code>&lt;iframe sandbox="allow-scripts"&gt;</code> с непрозрачным origin (<code>null</code>) и общаются с клиентом через <code>postMessage</code> RPC с проверкой прав и автоматической очисткой ресурсов (<code>onDestroy</code>).
                </p>
                <div className={styles.permGrid}>
                  <div className={styles.permCard}>
                    <div className={styles.permHeader}>
                      <span className={buildClassName(styles.permBadge, styles.permSafe)}>Обычные права</span>
                    </div>
                    <div className={styles.permList}>
                      <code>dom.style</code> · <code>storage.local</code> · <code>events.keyboard</code> · <code>ui.toast</code>
                    </div>
                  </div>
                  <div className={styles.permCard}>
                    <div className={styles.permHeader}>
                      <span className={buildClassName(styles.permBadge, styles.permDanger)}>Повышенные права</span>
                    </div>
                    <div className={styles.permList}>
                      <code>telegram.store</code> · <code>telegram.updates</code> · <code>network.intercept</code> · <code>network.raw</code> · <code>desktop.ipc</code> · <code>credentials</code> · <code>media.system</code>
                    </div>
                  </div>
                </div>
              </div>

              <div className={styles.section}>
                <div className={styles.sectionTitle}>API Объект window.ethernet</div>
                <div className={styles.codeBlockWrapper}>
                  <div className={styles.codeHeader}>
                    <span>Доступные методы песочницы v3</span>
                    <button
                      type="button"
                      className={styles.copyBtn}
                      onClick={() => copyToClipboard(RUNTIME_API_CODE, 'api-spec')}
                    >
                      <Icon name="copy" />
                      <span>{copiedKey === 'api-spec' ? getEthernetString(lang, 'EthernetCopied') : 'Копировать'}</span>
                    </button>
                  </div>
                  <pre className={styles.codeBlock}>{RUNTIME_API_CODE}</pre>
                </div>
              </div>

              <div className={styles.section}>
                <div className={styles.sectionTitle}>Настройки плагинов, IPC и Медиа</div>
                <ul className={styles.list}>
                  <li><strong>Настройки плагинов:</strong> карточка каждого плагина в разделе «Настройки плагинов» (иконка Asterisk) автоматически отображает переключатели прав и ваш UI из <code>registerSettingsView(container)</code>.</li>
                  <li><strong>События и стор:</strong> <code>api.onRequest(cb)</code> наблюдает за API-запросами (<code>network.intercept</code>), <code>api.onUpdate(cb)</code> / <code>afterUpdate(cb)</code> слушают входящие события (<code>telegram.updates</code>), <code>store.getGlobal()</code> отдаёт санитизированный снимок стора.</li>
                  <li><strong>Desktop IPC:</strong> при <code>desktop.ipc</code> доступен <code>window.desktopBridge</code> со строгим белым списком команд (<code>modGet</code>, <code>themesList</code>, <code>networkGeoInfo</code>, <code>mediaGetSystemState</code>, <code>getProcessMemoryStats</code>, <code>showNotification</code>).</li>
                  <li><strong>SMTC Медиа:</strong> <code>ethernet.media.getSystemState()</code> и <code>controlSystem()</code> (требует <code>media.system</code>).</li>
                </ul>
              </div>
            </>
          )}

          {/* 3. API ДЛЯ ИИ / LLM */}
          {activeTab === 'ai' && (
            <>
              <div className={styles.section}>
                <div className={styles.sectionTitle}>
                  <Icon name="ai" />
                  <span>Правила для Нейросетей и LLM (v3)</span>
                </div>
                <p className={styles.text}>
                  При генерации кода тем и плагинов для Ethernet v3 используйте только актуальные спецификации:
                </p>
                <ul className={styles.list}>
                  <li><strong>Темы:</strong> Чистый CSS с блоком <code>:root</code>, переменными палитры <code>--color-*</code>, скруглениями <code>--border-radius-*</code>, <code>--blur-*</code> (<code>true</code>/<code>false</code>), <code>--animation-curve</code> (4 числа без <code>cubic-bezier()</code>), <code>--ui-scale</code>, <code>--emoji-sidebar</code> и директивой <code>@colorScheme</code>.</li>
                  <li><strong>Плагины:</strong> Указывайте все нужные <code>@permissions</code> в JSDoc (включая <code>ui.toast</code> и <code>media.system</code> при использовании), оборачивайте код в IIFE и регистрируйте очистку через <code>onDestroy</code>.</li>
                  <li><strong>Песочница:</strong> Используйте только свойства <code>window.ethernet</code> (<code>id</code>, <code>version</code>, <code>hasPermission</code>, <code>storage</code>, <code>toast</code>, <code>addStyle</code>, <code>log</code>, <code>on</code>, <code>off</code>, <code>emit</code>, <code>onDestroy</code>, <code>registerSettingsView</code>, <code>refreshSettingsView</code>, <code>media</code>, <code>api</code>, <code>store</code>).</li>
                  <li><strong>UI настроек:</strong> В <code>registerSettingsView(container)</code> создавайте <code>div/span/p/label/button/input</code> с обработчиками <code>onclick</code>/<code>onchange</code> и вызывайте <code>refreshSettingsView()</code> при смене состояния.</li>
                  <li><strong>Запреты:</strong> <code>eval</code>, <code>new Function</code>, <code>require</code>, <code>process.*</code>, прямое обращение к <code>window.parent</code> и <code>alert/confirm</code> запрещены.</li>
                </ul>
              </div>

              <div className={styles.section}>
                <div className={styles.sectionTitle}>Системный промпт для генерации темы v3</div>
                <div className={styles.codeBlockWrapper}>
                  <div className={styles.codeHeader}>
                    <span>Промпт для ChatGPT / Claude / Gemini</span>
                    <button
                      type="button"
                      className={styles.copyBtn}
                      onClick={() => copyToClipboard(PROMPT_THEME, 'prompt-theme')}
                    >
                      <Icon name="copy" />
                      <span>{copiedKey === 'prompt-theme' ? getEthernetString(lang, 'EthernetCopied') : 'Копировать'}</span>
                    </button>
                  </div>
                  <pre className={styles.codeBlock}>{PROMPT_THEME}</pre>
                </div>
              </div>

              <div className={styles.section}>
                <div className={styles.sectionTitle}>Системный промпт для генерации плагина v3</div>
                <div className={styles.codeBlockWrapper}>
                  <div className={styles.codeHeader}>
                    <span>Промпт для написания плагина</span>
                    <button
                      type="button"
                      className={styles.copyBtn}
                      onClick={() => copyToClipboard(PROMPT_PLUGIN, 'prompt-plugin')}
                    >
                      <Icon name="copy" />
                      <span>{copiedKey === 'prompt-plugin' ? getEthernetString(lang, 'EthernetCopied') : 'Копировать'}</span>
                    </button>
                  </div>
                  <pre className={styles.codeBlock}>{PROMPT_PLUGIN}</pre>
                </div>
              </div>
            </>
          )}

          {/* 4. ГОТОВЫЕ ПРИМЕРЫ */}
          {activeTab === 'examples' && (
            <>
              <div className={styles.section}>
                <div className={styles.sectionTitle}>
                  <Icon name="code" />
                  <span>Пример 1: Плагин «Quick Focus» (Настройки + Хоткей + Toast)</span>
                </div>
                <div className={styles.codeBlockWrapper}>
                  <div className={styles.codeHeader}>
                    <span>quick-focus.js</span>
                    <button
                      type="button"
                      className={styles.copyBtn}
                      onClick={() => copyToClipboard(EXAMPLE_FOCUS_CODE, 'ex-focus')}
                    >
                      <Icon name="copy" />
                      <span>{copiedKey === 'ex-focus' ? getEthernetString(lang, 'EthernetCopied') : 'Копировать'}</span>
                    </button>
                  </div>
                  <pre className={styles.codeBlock}>{EXAMPLE_FOCUS_CODE}</pre>
                </div>
              </div>

              <div className={styles.section}>
                <div className={styles.sectionTitle}>
                  <Icon name="code" />
                  <span>Пример 2: Монитор обновлений и аудита API</span>
                </div>
                <div className={styles.codeBlockWrapper}>
                  <div className={styles.codeHeader}>
                    <span>activity-audit.js</span>
                    <button
                      type="button"
                      className={styles.copyBtn}
                      onClick={() => copyToClipboard(EXAMPLE_AUDIT_CODE, 'ex-audit')}
                    >
                      <Icon name="copy" />
                      <span>{copiedKey === 'ex-audit' ? getEthernetString(lang, 'EthernetCopied') : 'Копировать'}</span>
                    </button>
                  </div>
                  <pre className={styles.codeBlock}>{EXAMPLE_AUDIT_CODE}</pre>
                </div>
              </div>

              <div className={styles.section}>
                <div className={styles.sectionTitle}>
                  <Icon name="brush" />
                  <span>Пример 3: Тема «Emerald OLED»</span>
                </div>
                <div className={styles.codeBlockWrapper}>
                  <div className={styles.codeHeader}>
                    <span>emerald-oled.css</span>
                    <button
                      type="button"
                      className={styles.copyBtn}
                      onClick={() => copyToClipboard(EXAMPLE_THEME_CODE, 'ex-theme')}
                    >
                      <Icon name="copy" />
                      <span>{copiedKey === 'ex-theme' ? getEthernetString(lang, 'EthernetCopied') : 'Копировать'}</span>
                    </button>
                  </div>
                  <pre className={styles.codeBlock}>{EXAMPLE_THEME_CODE}</pre>
                </div>
              </div>
            </>
          )}
        </div>

        {/* MODAL FOOTER */}
        <div className={styles.modalFooter}>
          <Button onClick={handleCopyFullMarkdown} color="translucent" className={styles.copyAllBtn}>
            <Icon name="copy" />
            <span>{copiedKey === 'full-md' ? getEthernetString(lang, 'EthernetCopied') : getEthernetString(lang, 'EthernetCopyMd')}</span>
          </Button>
        </div>
      </div>
    </Modal>
  );
};

// --- CODE CONSTANTS ---

const THEME_TEMPLATE_CODE = `/* Ethernet Telegram Theme: Obsidian v3 */
/* @name Obsidian v3 */
/* @author Ethernet Community */
/* @version 3.0.0 */
/* @colorScheme dark */
/* @description Контрастная тема для Ethernet v3 */
/* @icon <svg viewBox="0 0 24 24"><path fill="currentColor" d="M12 2L2 7l10 5 10-5-10-5zM2 17l10 5 10-5M2 12l10 5 10-5"/></svg> */

:root {
  --color-background: #181818;
  --theme-background-color: #181818;
  --color-background-secondary: #1d1d1d;
  --color-background-sidebar: #181818;
  --color-background-own: #212021;
  --color-chat-active: #262627;
  --color-primary: #e65c98;
  --color-send-button: #bcbcbc;
  --color-icon-buttons: #ffffff;
  --color-text: #e7e7e7;
  --color-text-secondary: #b8b8b8;
  --color-links: #e2e2e2;
  --color-text-meta-colored: #cccccc;
  --color-message-meta-own: #cccccc;
  --color-borders: #2a2d34;
  --color-dividers: #24272e;

  --border-radius-ui: 16px;
  --border-radius-topbar: 24px;
  --border-radius-folders-sidebar: 1.5rem;
  --border-radius-messages: 16px;
  --border-radius-buttons: 12px;
  --border-radius-input: 24px;
  --border-radius-avatars: 50%;
  --blur-strength: 20px;
  --blur-glare: 40%;
  --blur-refraction: 60%;
  --blur-sidebar: true;
  --blur-header: false;
  --blur-bubbles: true;
  --blur-menus: false;
  --animation-duration: 90ms;
  --animation-curve: 0.03, 0.97, 0.19, 0.99;
  --profile-open-mode: shift;
  --media-message-width: standard;
  --ui-scale: 100%;
  --emoji-sidebar: false;
}`;

const RUNTIME_API_CODE = `// window.ethernet (sandboxed plugin API v3)
const {
  id,                   // ID плагина (string)
  version,              // Версия API ("0.2.0")
  hasPermission,        // (perm) => boolean
  storage,              // { get(k, def), set(k, v), remove(k), clear() } (storage.local)
  toast,                // (msg | { message }) => boolean (ui.toast)
  api,                  // { onRequest, onUpdate, afterUpdate }
  store,                // { getGlobal(), getActions(), subscribe(cb) } (telegram.store)
  on,                   // События ('keydown' требует events.keyboard)
  off,                  // Отписка от событий
  emit,                 // Локальные и межплагинные события
  addStyle,             // CSS в DOM (dom.style)
  log,                  // Лог с бейджем [pluginId]
  onDestroy,            // Очистка при выгрузке/отключении
  registerSettingsView, // UI в разделе «Настройки плагинов»
  refreshSettingsView,  // Перерисовка UI настроек
  media                 // { getSystemState(), controlSystem(action, val) } (media.system)
} = window.ethernet;

// При выданном @permissions desktop.ipc:
// window.desktopBridge.modGet() / themesList() / getProcessMemoryStats() / showNotification()

registerSettingsView((container) => {
  const btn = document.createElement('button');
  btn.className = 'Button primary smaller';
  btn.textContent = storage.get('on', true) ? 'Статус: ВКЛ' : 'Статус: ВЫКЛ';
  btn.onclick = () => {
    storage.set('on', !storage.get('on', true));
    refreshSettingsView();
  };
  container.appendChild(btn);
});

onDestroy(() => {
  // Снять кастомные таймеры / подписки
});`;

const PROMPT_THEME = `Ты — дизайнер интерфейсов для Ethernet Telegram Client v3.
Создай тему в формате CSS с метаданными (@name, @author, @version, @colorScheme dark|light) и блоком :root:
- --color-background, --color-background-secondary, --color-background-sidebar, --color-background-own, --color-chat-active
- --color-primary, --color-send-button, --color-icon-buttons, --color-text, --color-text-secondary
- --color-links, --color-text-meta-colored, --color-message-meta-own, --color-borders, --color-dividers
- --border-radius-ui (16px), -topbar (24px), -folders-sidebar (1.5rem), -messages (16px), -buttons (12px), -input (24px), -avatars (50%)
- --blur-strength (20px), --blur-glare (40%), --blur-refraction (60%), --blur-sidebar / -header / -bubbles / -menus (true|false)
- --animation-duration (90ms), --animation-curve (4 числа без cubic-bezier), --ui-scale (100%), --emoji-sidebar (false)`;

const PROMPT_PLUGIN = `Ты — разработчик расширений для Ethernet Telegram Client v3.
Плагин работает в изолированном <iframe sandbox="allow-scripts"> через RPC.
Напиши IIFE плагин с JSDoc-шапкой:
/**
 * @name My Plugin
 * @description Краткое описание
 * @version 1.0.0
 * @author User
 * @permissions dom.style, storage.local, ui.toast
 */
(function() {
  'use strict';
  const { api, store, storage, toast, addStyle, log, on, onDestroy, registerSettingsView, refreshSettingsView, media } = window.ethernet;
  onDestroy(() => {});
})();
Правила:
1. Допустимые права: dom.style, storage.local, events.keyboard, ui.toast, telegram.store, telegram.updates, network.intercept, network.raw, desktop.ipc, credentials, media.system.
2. UI настроек задаётся в registerSettingsView(container) через standard DOM (button, input, label, div, span) + refreshSettingsView().
3. Запрещены eval, new Function, require, process.*, window.parent, alert.`;

const EXAMPLE_FOCUS_CODE = `/**
 * @name Quick Focus
 * @description Затемняет левый список по Ctrl+Shift+F и добавляет тумблер в Настройки плагинов
 * @version 1.1.0
 * @author Ethernet Community
 * @permissions dom.style, events.keyboard, storage.local, ui.toast
 */
(function () {
  'use strict';
  const { storage, addStyle, toast, on, registerSettingsView, refreshSettingsView, onDestroy } = window.ethernet;

  function applyFocus() {
    const enabled = Boolean(storage.get('focusEnabled', false));
    addStyle(
      enabled ? '#LeftColumn { opacity: 0.48 !important; transition: opacity .2s ease; }' : '',
      'quick-focus-css'
    );
  }

  registerSettingsView((container) => {
    const enabled = Boolean(storage.get('focusEnabled', false));
    const btn = document.createElement('button');
    btn.className = 'Button primary smaller';
    btn.textContent = enabled ? 'Фокус-режим: ВКЛ' : 'Фокус-режим: ВЫКЛ';
    btn.onclick = () => {
      storage.set('focusEnabled', !enabled);
      applyFocus();
      refreshSettingsView();
      toast(!enabled ? 'Фокус-режим включён' : 'Фокус-режим выключен');
    };
    container.appendChild(btn);
  });

  const offKey = on('keydown', ({ key, ctrl, shift }) => {
    if (ctrl && shift && String(key).toLowerCase() === 'f') {
      storage.set('focusEnabled', !storage.get('focusEnabled', false));
      applyFocus();
      refreshSettingsView();
    }
  });

  applyFocus();
  onDestroy(() => {
    if (offKey) offKey();
    addStyle('', 'quick-focus-css');
  });
})();`;

const EXAMPLE_AUDIT_CODE = `/**
 * @name Activity Audit
 * @description Логирует редактирование сообщений и исходящие методы API
 * @version 1.0.0
 * @author Ethernet Community
 * @permissions telegram.updates, network.intercept
 */
(function () {
  'use strict';
  const { log, api, onDestroy } = window.ethernet;

  const offReq = api.onRequest((method) => {
    log('[API]', method);
  });

  const offUpd = api.onUpdate((update) => {
    if (update?.['@type'] === 'updateEditMessage' || update?.['@type'] === 'updateEditChannelMessage') {
      log('[Edited]', update.message?.id);
    }
  });

  onDestroy(() => {
    if (offReq) offReq();
    if (offUpd) offUpd();
  });
})();`;

const EXAMPLE_THEME_CODE = `/* @name Emerald OLED */
/* @colorScheme dark */
:root {
  --color-background: #000000;
  --theme-background-color: #000000;
  --color-background-secondary: #0d1410;
  --color-background-sidebar: #000000;
  --color-background-own: #13241b;
  --color-primary: #10b981;
  --color-send-button: #10b981;
  --color-icon-buttons: #e6f4ea;
  --color-text: #e6f4ea;
  --color-text-secondary: #85a894;
  --color-links: #34d399;
  --color-text-meta-colored: #10b981;
  --color-message-meta-own: #10b981;
  --color-borders: #1a2e22;
  --color-dividers: #122018;

  --border-radius-ui: 16px;
  --border-radius-topbar: 24px;
  --border-radius-messages: 18px;
  --border-radius-buttons: 12px;
  --border-radius-input: 24px;
  --blur-strength: 12px;
  --blur-sidebar: true;
  --blur-header: true;
  --blur-bubbles: true;
  --blur-menus: true;
  --animation-duration: 120ms;
  --animation-curve: 0.03, 0.97, 0.19, 0.99;
}`;

const FULL_MARKDOWN_DOCS = `# Документация Ethernet Client v3: Темы и Плагины

## 1. Темы (Theme Engine v3) и Формат .eth
- Форматы: \`.css\` (метаданные \`@name\`, \`@author\`, \`@version\`, \`@colorScheme dark|light\`, \`@icon\`, \`@wallpaper\`) и \`.eth\` (\`format: "ethernet-v1"\`, \`type: "theme" | "plugin" | "bundle"\`).
- Переменные CSS:
  - Цвета: \`--color-background\`, \`--color-background-secondary\`, \`--color-background-own\`, \`--color-background-sidebar\`, \`--color-chat-active\`, \`--color-primary\`, \`--color-send-button\`, \`--color-icon-buttons\`, \`--color-text\`, \`--color-text-secondary\`, \`--color-links\`, \`--color-text-meta-colored\`, \`--color-message-meta-own\`, \`--color-borders\`, \`--color-dividers\`
  - Скругления: \`--border-radius-ui\`, \`--border-radius-topbar\`, \`--border-radius-folders-sidebar\`, \`--border-radius-messages\`, \`--border-radius-buttons\`, \`--border-radius-input\`, \`--border-radius-avatars\`
  - Стекло и раскладка v3: \`--blur-strength\`, \`--blur-glare\`, \`--blur-refraction\`, \`--blur-sidebar/-header/-bubbles/-menus\`, \`--animation-duration\`, \`--animation-curve\`, \`--animations-disabled\`, \`--ethernet-disable-snap-effect\`, \`--ui-scale\`, \`--emoji-sidebar\`, \`--profile-open-mode\`, \`--media-message-width\`, \`--hide-titlebar\`

## 2. Плагины (Opaque-Origin Sandbox)
Плагины запускаются в \`<iframe sandbox="allow-scripts">\` через RPC.
- Обычные права: \`dom.style\`, \`storage.local\`, \`events.keyboard\`, \`ui.toast\`
- Повышенные права: \`telegram.store\`, \`telegram.updates\`, \`network.intercept\`, \`network.raw\`, \`desktop.ipc\`, \`credentials\`, \`media.system\`
- \`registerSettingsView(container)\` рендерит настройки прямо в карточке на экране «Настройки плагинов».
`;

export default memo(DocumentationModal);
