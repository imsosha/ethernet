import type { FC } from '../../../lib/teact/teact';
import { memo, useEffect, useRef, useState } from '../../../lib/teact/teact';

import buildClassName from '../../../util/buildClassName';
import { getEthernetString } from '../../../util/ethernetLang';
import { formatVersion, isSvgIcon, sanitizeSvg } from '../../../util/svgIconUtils';
import useHistoryBack from '../../../hooks/useHistoryBack';
import useLang from '../../../hooks/useLang';
import useLastCallback from '../../../hooks/useLastCallback';

import Icon from '../../common/icons/Icon';
import Island from '../../gili/layout/Island';
import Button from '../../ui/Button';
import ListItem from '../../ui/ListItem';
import Loading from '../../ui/Loading';
import Switcher from '../../ui/Switcher';

import styles from './SettingsEthernetPluginSettings.module.scss';

type OwnProps = {
  isActive?: boolean;
  onReset: () => void;
};

type PluginInfo = {
  id: string;
  name: string;
  description?: string;
  version?: string;
  author?: string;
  icon?: string;
  themeDependency?: string;
  requiredForTheme?: string;
  enabled: boolean;
  permissions?: string[];
  grantedPermissions?: Record<string, boolean>;
  hasDangerousPermissions?: boolean;
  hasActiveDangerousPermissions?: boolean;
};

const DANGEROUS_PERMS_SET = new Set([
  'credentials',
  'telegram.updates',
  'network.intercept',
  'network.raw',
  'telegram.store',
  'desktop.ipc',
  'media.system',
]);

const PluginCustomSettingsMount: FC<{ pluginId: string }> = memo(({ pluginId }) => {
  const containerRef = useRef<HTMLDivElement>();

  useEffect(() => {
    const mount = () => {
      const container = containerRef.current;
      const renderFn = (window as any).__ethernetRenderPluginSettings;
      if (container && typeof renderFn === 'function') {
        renderFn(pluginId, container);
      }
    };

    mount();
    const timer = setTimeout(mount, 40);
    window.addEventListener('ethernet:plugins-updated', mount);

    return () => {
      clearTimeout(timer);
      window.removeEventListener('ethernet:plugins-updated', mount);
      if (containerRef.current) {
        containerRef.current.innerHTML = '';
      }
    };
  }, [pluginId]);

  return (
    <div
      ref={containerRef}
      id={`ethernet-plugin-custom-settings-${pluginId}`}
      className={styles.customSettingsContainer}
    />
  );
});

const SettingsEthernetPluginSettings: FC<OwnProps> = ({ isActive, onReset }) => {
  const lang = useLang();
  const [plugins, setPlugins] = useState<PluginInfo[] | undefined>();
  const [hasPendingReload, setHasPendingReload] = useState(false);

  useHistoryBack({
    isActive,
    onBack: onReset,
  });

  const loadPlugins = useLastCallback(async () => {
    try {
      const api = window.ethernetDesktop || window.hermesDesktop;
      const list = api ? await api.pluginsList() : [];
      if (list) {
        const disabledSet = new Set(list.filter((p: PluginInfo) => !p.enabled).map((p: PluginInfo) => p.id));
        (window as any).__ethernetDisabledPlugins = disabledSet;
        (window as any).__hermesDisabledPlugins = disabledSet;
      }
      setPlugins(list || []);
    } catch (err) {
      // eslint-disable-next-line no-console
      console.error('[ethernet] pluginsList failed:', err);
      setPlugins([]);
    }
  });

  useEffect(() => {
    loadPlugins();
    const handleUpdate = () => {
      loadPlugins();
    };
    window.addEventListener('ethernet:plugins-updated', handleUpdate);
    return () => {
      window.removeEventListener('ethernet:plugins-updated', handleUpdate);
    };
  }, [loadPlugins]);

  const handleToggle = useLastCallback(async (plugin: PluginInfo) => {
    const api = window.ethernetDesktop || window.hermesDesktop;
    if (!api) return;
    await api.pluginToggle(plugin.id);
    const updated = await api.pluginsList();
    if (updated) {
      const disabledSet = new Set(updated.filter((p: PluginInfo) => !p.enabled).map((p: PluginInfo) => p.id));
      (window as any).__ethernetDisabledPlugins = disabledSet;
      (window as any).__hermesDisabledPlugins = disabledSet;
    }
    setHasPendingReload(true);
    await loadPlugins();
    window.dispatchEvent(new CustomEvent('ethernet:plugins-updated'));
  });

  const handleTogglePermission = useLastCallback(async (pluginId: string, permission: string, granted: boolean) => {
    const api = (window.ethernetDesktop || window.hermesDesktop) as any;
    if (!api?.pluginSetPermission) return;
    await api.pluginSetPermission(pluginId, permission, granted);

    setPlugins((prev) => prev?.map((p) => {
      if (p.id !== pluginId) return p;
      const updatedGranted = { ...(p.grantedPermissions || {}), [permission]: granted };
      return {
        ...p,
        grantedPermissions: updatedGranted,
        hasActiveDangerousPermissions: (p.permissions || []).some((perm) =>
          DANGEROUS_PERMS_SET.has(perm) && updatedGranted[perm] === true
        ),
      };
    }));

    setHasPendingReload(true);
    window.dispatchEvent(new CustomEvent('ethernet:plugins-updated'));
  });

  return (
    <div className="settings-content custom-scroll">
      {plugins === undefined ? (
        <Loading />
      ) : plugins.length === 0 ? (
        <Island className={styles.emptyIsland}>
          <div className={styles.emptyState}>
            <Icon name="link" className={styles.emptyIcon} />
            <div className={styles.emptyTitle}>
              {getEthernetString(lang, 'EthernetPluginSettingsEmpty')}
            </div>
            <div className={styles.emptyDesc}>
              {getEthernetString(lang, 'EthernetPluginSettingsEmptyDesc')}
            </div>
          </div>
        </Island>
      ) : (
        plugins.map((plugin) => (
          <Island key={plugin.id} className={styles.pluginBlock}>
            <div className={styles.pluginHeader}>
              <div className={styles.pluginHeaderLeft}>
                {plugin.icon && isSvgIcon(plugin.icon) ? (
                  <div
                    className={styles.customSvgIcon}
                    dangerouslySetInnerHTML={{ __html: sanitizeSvg(plugin.icon) }}
                  />
                ) : (
                  <div className={styles.defaultPluginIcon}>
                    <Icon name="link" className={styles.defaultIconGraphic} />
                  </div>
                )}
                <div className={styles.pluginTitleCol}>
                  <div className={styles.pluginTitleRow}>
                    <span className={styles.pluginName}>{plugin.name}</span>
                    {plugin.version && (
                      <span className={styles.versionBadge}>{formatVersion(plugin.version)}</span>
                    )}
                    {(plugin.themeDependency || plugin.requiredForTheme) && (
                      <span className={styles.themeDepBadge}>
                        <Icon name="brush" className={styles.themeBadgeIcon} />
                        <span>{plugin.themeDependency || plugin.requiredForTheme}</span>
                      </span>
                    )}
                  </div>
                  {(plugin.description || plugin.author) && (
                    <span className={styles.pluginSubtitle}>
                      {plugin.description || plugin.author}
                    </span>
                  )}
                </div>
              </div>
              <Switcher
                label={plugin.name}
                checked={plugin.enabled}
                onCheck={() => handleToggle(plugin)}
              />
            </div>

            {plugin.hasDangerousPermissions && (
              <div className={styles.warningBox}>
                <span>{getEthernetString(lang, 'EthernetPluginDangerousWarning')}</span>
              </div>
            )}

            <PluginCustomSettingsMount pluginId={plugin.id} />

            {plugin.permissions && plugin.permissions.length > 0 ? (
              <div className={styles.permissionsGroup}>
                <div className={styles.permissionsSectionTitle}>
                  {getEthernetString(lang, 'EthernetPluginPermissions')}
                </div>
                {plugin.permissions.map((perm) => {
                  const explicit = plugin.grantedPermissions?.[perm];
                  const isGranted = explicit !== undefined ? Boolean(explicit) : !DANGEROUS_PERMS_SET.has(perm);
                  const isDangerous = DANGEROUS_PERMS_SET.has(perm);
                  const titleKey = `EthernetPerm_${perm.replace('.', '_')}`;
                  const descKey = `EthernetPermDesc_${perm.replace('.', '_')}`;

                  return (
                    <ListItem
                      key={perm}
                      multiline
                      narrow
                      onClick={() => handleTogglePermission(plugin.id, perm, !isGranted)}
                      rightElement={(
                        <Switcher
                          label={getEthernetString(lang, titleKey)}
                          checked={isGranted}
                          onCheck={(checked) => handleTogglePermission(plugin.id, perm, checked)}
                        />
                      )}
                    >
                      <div className={styles.permTitleRow}>
                        <span className="title">{getEthernetString(lang, titleKey)}</span>
                        {isDangerous && (
                          <span className={styles.dangerousTag}>
                            {getEthernetString(lang, 'EthernetPermissionDangerous')}
                          </span>
                        )}
                      </div>
                      <span className="subtitle">{getEthernetString(lang, descKey)}</span>
                    </ListItem>
                  );
                })}
              </div>
            ) : (
              <div className={styles.noPermissionsText}>
                {getEthernetString(lang, 'EthernetPluginNoPermissions')}
              </div>
            )}
          </Island>
        ))
      )}

      {hasPendingReload && (
        <Island className={styles.reloadIsland}>
          <div className={styles.reloadBannerContent}>
            <Icon name="replace" className={styles.reloadIcon} />
            <div className={styles.reloadBannerText}>
              <span className={styles.reloadTitle}>
                {getEthernetString(lang, 'EthernetReloadClientPrompt')}
              </span>
              <span className={styles.reloadSubtitle}>
                {getEthernetString(lang, 'EthernetReloadRequired')}
              </span>
            </div>
          </div>
          <div className={styles.reloadBannerActions}>
            <Button
              size="smaller"
              className={styles.reloadBtn}
              onClick={() => {
                const api = window.ethernetDesktop || window.hermesDesktop;
                if (api) api.reload();
              }}
            >
              {getEthernetString(lang, 'EthernetActionReload')}
            </Button>
            <Button
              size="smaller"
              color="translucent"
              className={styles.dismissBtn}
              onClick={() => setHasPendingReload(false)}
            >
              {getEthernetString(lang, 'EthernetActionLater')}
            </Button>
          </div>
        </Island>
      )}
    </div>
  );
};

export default memo(SettingsEthernetPluginSettings);
