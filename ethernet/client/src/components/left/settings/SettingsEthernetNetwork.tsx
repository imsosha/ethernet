import type { FC } from '../../../lib/teact/teact';
import {
  memo,
  useCallback,
  useEffect,
  useMemo,
  useState,
} from '../../../lib/teact/teact';

import { callApi } from '../../../api/gramjs';
import buildClassName from '../../../util/buildClassName';
import { getEthernetString } from '../../../util/ethernetLang';
import useHistoryBack from '../../../hooks/useHistoryBack';
import useLang from '../../../hooks/useLang';

import Icon from '../../common/icons/Icon';
import Island from '../../gili/layout/Island';
import Button from '../../ui/Button';
import Modal from '../../ui/Modal';
import Switcher from '../../ui/Switcher';

import styles from './SettingsEthernetNetwork.module.scss';

type OwnProps = {
  isActive?: boolean;
  onReset: () => void;
};

export type ProxyProtocol = 'mtproto' | 'webproxy' | 'socks5' | 'socks4' | 'http' | 'https';

export type ProxyConfig = {
  id: string;
  name: string;
  protocol: ProxyProtocol;
  server: string;
  port: number;
  secret?: string;
  path?: string;
  auth?: {
    username?: string;
    password?: string;
  };
  rawLink?: string;
  ping?: number;
};

const DEFAULT_TG_WS_EDGE_IP = '149.154.167.220';

const TG_WS_EDGE_PRESETS: { ip: string; label: string }[] = [
  { ip: '149.154.167.220', label: '149.154.167.220 — DC2 / EU (Default)' },
  { ip: '149.154.167.51', label: '149.154.167.51 — DC2 (Amsterdam)' },
  { ip: '149.154.167.91', label: '149.154.167.91 — DC4 (Amsterdam)' },
  { ip: '149.154.175.53', label: '149.154.175.53 — DC1 (Miami, US)' },
  { ip: '149.154.175.100', label: '149.154.175.100 — DC3 (Miami, US)' },
  { ip: '91.108.56.130', label: '91.108.56.130 — DC5 (Singapore)' },
];

type TgWsBypassState = {
  enabled: boolean;
  edgeIp: string;
};

type ProxyState = {
  enabled: boolean;
  activeProxyId: string | null;
  proxies: ProxyConfig[];
  tgWsBypass: TgWsBypassState;
};

const PROTOCOL_HIERARCHY: Record<ProxyProtocol, number> = {
  mtproto: 0,
  webproxy: 1,
  socks5: 2,
  socks4: 3,
  http: 4,
  https: 5,
};

function normalizeProtocol(raw?: string): ProxyProtocol {
  const lower = (raw || '').trim().toLowerCase();
  if (lower === 'mtproto') return 'mtproto';
  if (lower === 'webproxy') return 'webproxy';
  if (lower === 'socks4') return 'socks4';
  if (lower === 'http') return 'http';
  if (lower === 'https') return 'https';
  return 'socks5';
}

function getDefaultPort(protocol: ProxyProtocol): number {
  switch (protocol) {
    case 'mtproto':
    case 'webproxy':
    case 'https':
      return 443;
    case 'http':
      return 8080;
    case 'socks5':
    case 'socks4':
    default:
      return 1080;
  }
}

function getProtocolLabel(protocol: ProxyProtocol): string {
  return protocol === 'webproxy' ? 'WEB' : protocol.toUpperCase();
}

function inspectMtprotoSecretMode(secret?: string): 'faketls' | 'padded' | 'standard' | 'invalid' | 'empty' {
  const trimmed = (secret || '').trim();
  if (!trimmed) return 'empty';
  if (/\s/.test(trimmed) || trimmed.length > 512) return 'invalid';

  try {
    let bytes: Uint8Array;
    if (trimmed.length % 2 === 0 && /^[0-9a-fA-F]+$/.test(trimmed)) {
      bytes = new Uint8Array(trimmed.length / 2);
      for (let i = 0; i < bytes.length; i++) {
        bytes[i] = parseInt(trimmed.slice(i * 2, i * 2 + 2), 16);
      }
    } else {
      const b64 = trimmed.replace(/-/g, '+').replace(/_/g, '/');
      const bin = atob(b64);
      bytes = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i++) {
        bytes[i] = bin.charCodeAt(i);
      }
    }

    if (bytes.length === 16) return 'standard';
    if (bytes.length === 17 && bytes[0] === 0xdd) return 'padded';
    if (bytes.length >= 18 && bytes[0] === 0xee) return 'faketls';
    return 'invalid';
  } catch {
    return 'invalid';
  }
}

function notifyNetworkChanged() {
  window.dispatchEvent(new CustomEvent('ethernet-network-changed'));
  window.dispatchEvent(new CustomEvent('hermes-network-changed'));
  void callApi('reconnectForProxy');
}

const SettingsEthernetNetwork: FC<OwnProps> = ({ isActive, onReset }) => {
  const lang = useLang();

  useHistoryBack({
    isActive,
    onBack: onReset,
  });

  const ethernet = (window as any).ethernetDesktop || (window as any).hermesDesktop;

  const [proxyState, setProxyState] = useState<ProxyState>({
    enabled: false,
    activeProxyId: null,
    proxies: [],
    tgWsBypass: { enabled: true, edgeIp: DEFAULT_TG_WS_EDGE_IP },
  });

  const [bypassEdgeInput, setBypassEdgeInput] = useState(DEFAULT_TG_WS_EDGE_IP);
  const [bypassError, setBypassError] = useState<string | null>(null);

  const [pings, setPings] = useState<Record<string, number>>({});
  const [testingPingId, setTestingPingId] = useState<string | null>(null);

  const [isModalOpen, setIsModalOpen] = useState(false);
  const [editingProxyId, setEditingProxyId] = useState<string | null>(null);
  const [modalTab, setModalTab] = useState<'link' | 'manual'>('link');
  const [formError, setFormError] = useState<string | null>(null);

  const [linkInput, setLinkInput] = useState('');
  const [formName, setFormName] = useState('');
  const [formProtocol, setFormProtocol] = useState<ProxyProtocol>('mtproto');
  const [formServer, setFormServer] = useState('');
  const [formPort, setFormPort] = useState(443);
  const [formSecret, setFormSecret] = useState('');
  const [formPath, setFormPath] = useState('');
  const [showSecret, setShowSecret] = useState(false);
  const [formUsername, setFormUsername] = useState('');
  const [formPassword, setFormPassword] = useState('');

  const applyState = useCallback((state: any) => {
    if (!state) return;
    const bypass = state.tgWsBypass && typeof state.tgWsBypass === 'object'
      ? {
        enabled: state.tgWsBypass.enabled !== false,
        edgeIp: String(state.tgWsBypass.edgeIp || DEFAULT_TG_WS_EDGE_IP),
      }
      : { enabled: true, edgeIp: DEFAULT_TG_WS_EDGE_IP };
    setProxyState({
      enabled: Boolean(state.enabled),
      activeProxyId: state.activeProxyId || null,
      proxies: Array.isArray(state.proxies) ? state.proxies : [],
      tgWsBypass: bypass,
    });
    setBypassEdgeInput(bypass.edgeIp);
  }, []);

  const loadState = useCallback(async () => {
    if (!ethernet) return;
    try {
      if (ethernet.proxyGetState) {
        const state = await ethernet.proxyGetState();
        applyState(state);
      }
    } catch (e) {
      console.error('[Network] Failed to load state', e);
    }
  }, [ethernet, applyState]);

  useEffect(() => {
    loadState();
  }, [loadState]);

  const sortedProxies = useMemo(() => {
    return [...proxyState.proxies].sort((a, b) => {
      const rankA = PROTOCOL_HIERARCHY[normalizeProtocol(a.protocol)] ?? 99;
      const rankB = PROTOCOL_HIERARCHY[normalizeProtocol(b.protocol)] ?? 99;
      return rankA - rankB;
    });
  }, [proxyState.proxies]);

  const handleToggleBypass = useCallback(async (nextEnabled?: boolean) => {
    if (!ethernet?.proxyBypassSet) return;
    setBypassError(null);
    const targetVal = typeof nextEnabled === 'boolean' ? nextEnabled : !proxyState.tgWsBypass.enabled;
    try {
      const nextState = await ethernet.proxyBypassSet(targetVal, bypassEdgeInput.trim() || DEFAULT_TG_WS_EDGE_IP);
      applyState(nextState);
      notifyNetworkChanged();
    } catch (err: any) {
      setBypassError(typeof err === 'string' ? err : (err?.message || 'Invalid Edge IP'));
    }
  }, [ethernet, proxyState.tgWsBypass.enabled, bypassEdgeInput, applyState]);

  const handleSaveBypassIp = useCallback(async (overrideIp?: string) => {
    if (!ethernet?.proxyBypassSet) return;
    setBypassError(null);
    const targetIp = (overrideIp ?? bypassEdgeInput).trim() || DEFAULT_TG_WS_EDGE_IP;
    try {
      const nextState = await ethernet.proxyBypassSet(proxyState.tgWsBypass.enabled, targetIp);
      applyState(nextState);
      notifyNetworkChanged();
    } catch (err: any) {
      setBypassError(typeof err === 'string' ? err : (err?.message || 'Invalid Edge IP'));
    }
  }, [ethernet, proxyState.tgWsBypass.enabled, bypassEdgeInput, applyState]);

  const handleToggleProxyMaster = useCallback(async (newVal?: boolean) => {
    if (!ethernet?.proxyToggle) return;
    const targetVal = typeof newVal === 'boolean' ? newVal : !proxyState.enabled;
    const newState: any = await ethernet.proxyToggle(targetVal);
    if (newState) {
      applyState(newState);
      if (newState.applyError) {
        alert(`${getEthernetString(lang, 'EthernetProxyApplyError')}: ${newState.applyError}`);
      }
      notifyNetworkChanged();
    }
  }, [ethernet, proxyState.enabled, applyState, lang]);

  const handleSetActiveProxy = async (id: string) => {
    if (!ethernet?.proxySetActive) return;
    const newState: any = await ethernet.proxySetActive(id);
    if (newState) {
      applyState(newState);
      if (newState.applyError) {
        alert(`${getEthernetString(lang, 'EthernetProxyApplyError')}: ${newState.applyError}`);
      }
      notifyNetworkChanged();
    }
  };

  const handleDeleteProxy = async (e: React.MouseEvent, id: string) => {
    e.stopPropagation();
    if (!ethernet?.proxyDelete) return;
    const newState = await ethernet.proxyDelete(id);
    if (newState) {
      applyState(newState);
      notifyNetworkChanged();
    }
  };

  const handleTestProxyPing = async (e: React.MouseEvent, proxy: ProxyConfig) => {
    e.stopPropagation();
    if (!ethernet?.proxyTestPing) return;
    setTestingPingId(proxy.id);
    try {
      const ms = await ethernet.proxyTestPing(proxy);
      setPings((prev) => ({ ...prev, [proxy.id]: ms }));
    } catch {
      setPings((prev) => ({ ...prev, [proxy.id]: -1 }));
    } finally {
      setTestingPingId(null);
    }
  };

  const handleOpenAddModal = () => {
    setEditingProxyId(null);
    setModalTab('link');
    setFormError(null);
    setLinkInput('');
    setFormName('');
    setFormProtocol('mtproto');
    setFormServer('');
    setFormPort(443);
    setFormSecret('');
    setFormPath('');
    setShowSecret(false);
    setFormUsername('');
    setFormPassword('');
    setIsModalOpen(true);
  };

  const handleOpenEditModal = (e: React.MouseEvent, proxy: ProxyConfig) => {
    e.stopPropagation();
    const normalizedProto = normalizeProtocol(proxy.protocol);
    setEditingProxyId(proxy.id);
    setModalTab('manual');
    setFormError(null);
    setLinkInput(proxy.rawLink || '');
    setFormName(proxy.name || '');
    setFormProtocol(normalizedProto);
    setFormServer(proxy.server || '');
    setFormPort(proxy.port || getDefaultPort(normalizedProto));
    setFormSecret(proxy.secret || '');
    setFormPath(proxy.path || '');
    setShowSecret(false);
    setFormUsername(proxy.auth?.username || '');
    setFormPassword(proxy.auth?.password || '');
    setIsModalOpen(true);
  };

  const handleProtocolChange = (protocol: ProxyProtocol) => {
    const prevDefault = getDefaultPort(formProtocol);
    setFormProtocol(protocol);
    setFormError(null);
    if (formPort === prevDefault || !formPort) {
      setFormPort(getDefaultPort(protocol));
    }
  };

  const handleSaveModal = async () => {
    if (!ethernet?.proxySave) return;
    setFormError(null);

    let configToSave: ProxyConfig | null = null;

    if (modalTab === 'link') {
      if (!linkInput.trim()) return;
      if (ethernet.proxyParseLink) {
        const parsed = await ethernet.proxyParseLink(linkInput.trim());
        if (parsed) {
          configToSave = {
            ...parsed,
            id: editingProxyId || parsed.id || Date.now().toString(36),
          };
        } else {
          setFormError(getEthernetString(lang, 'ProxyInvalidLink'));
          return;
        }
      }
    } else {
      if (!formServer.trim()) {
        setFormError(getEthernetString(lang, 'ProxyServer'));
        return;
      }

      if (formProtocol === 'mtproto') {
        const secMode = inspectMtprotoSecretMode(formSecret);
        if (secMode === 'empty' || secMode === 'invalid') {
          setFormError(getEthernetString(lang, 'ProxyModeInvalidSecret'));
          return;
        }
      } else if (formProtocol === 'webproxy' && formSecret.trim()) {
        const secMode = inspectMtprotoSecretMode(formSecret);
        if (secMode === 'invalid') {
          setFormError(getEthernetString(lang, 'ProxyModeInvalidSecret'));
          return;
        }
      }

      const labelPrefix = getProtocolLabel(formProtocol);
      const effectivePort = Number(formPort) || getDefaultPort(formProtocol);
      configToSave = {
        id: editingProxyId || Date.now().toString(36),
        name: formName.trim() || `${labelPrefix} ${formServer.trim()}:${effectivePort}`,
        protocol: formProtocol,
        server: formServer.trim(),
        port: effectivePort,
        secret: (formProtocol === 'mtproto' || formProtocol === 'webproxy') && formSecret.trim()
          ? formSecret.trim()
          : undefined,
        path: formProtocol === 'webproxy' && formPath.trim()
          ? formPath.trim()
          : undefined,
        auth: (formProtocol !== 'mtproto' && formProtocol !== 'webproxy' && (formUsername.trim() || formPassword.trim()))
          ? {
            username: formUsername.trim() || undefined,
            password: formPassword.trim() || undefined,
          }
          : undefined,
      };
    }

    if (configToSave) {
      try {
        const newState: any = await ethernet.proxySave(configToSave);
        if (newState) {
          applyState(newState);
          if (newState.applyError) {
            alert(`${getEthernetString(lang, 'EthernetProxyApplyError')}: ${newState.applyError}`);
          }
          notifyNetworkChanged();
        }
        setIsModalOpen(false);
      } catch (err: any) {
        setFormError(typeof err === 'string' ? err : (err?.message || 'Failed to save proxy'));
      }
    }
  };

  const activeProxy = useMemo(() => {
    return proxyState.proxies.find((p) => p.id === proxyState.activeProxyId) || null;
  }, [proxyState.proxies, proxyState.activeProxyId]);

  const secretMode = useMemo(() => inspectMtprotoSecretMode(formSecret), [formSecret]);

  const renderBadgeClass = (protocol: ProxyProtocol) => {
    switch (protocol) {
      case 'mtproto':
        return styles.badgeMtproto;
      case 'webproxy':
        return styles.badgeWebproxy;
      case 'socks5':
      case 'socks4':
        return styles.badgeSocks;
      case 'http':
      case 'https':
      default:
        return styles.badgeHttp;
    }
  };

  const renderSecurityTag = (p: ProxyConfig) => {
    const proto = normalizeProtocol(p.protocol);
    if (proto === 'mtproto') {
      const m = inspectMtprotoSecretMode(p.secret);
      if (m === 'faketls') return 'Fake-TLS';
      if (m === 'padded') return 'Padded';
      return 'Standard';
    }
    if (proto === 'webproxy') {
      return p.secret ? 'WEB Bridge' : 'TLS WSS';
    }
    return null;
  };

  const activeProto = activeProxy ? normalizeProtocol(activeProxy.protocol) : null;

  return (
    <div className="settings-content custom-scroll">
      {/* TG WS */}
      <Island className={styles.sectionIsland}>
        <div className={styles.row} onClick={() => handleToggleBypass(!proxyState.tgWsBypass.enabled)}>
          <div className={styles.titleGroup}>
            <span className={styles.titleText}>{getEthernetString(lang, 'BypassToggle')}</span>
          </div>
          <div onClick={(e) => e.stopPropagation()}>
            <Switcher
              id="tg-ws-bypass-switch"
              label={getEthernetString(lang, 'BypassToggle')}
              checked={proxyState.tgWsBypass.enabled}
              onCheck={(val) => handleToggleBypass(val)}
            />
          </div>
        </div>

        {proxyState.tgWsBypass.enabled && (
          <div className={styles.bypassEdgeColumn}>
            <select
              className={styles.formSelect}
              value={TG_WS_EDGE_PRESETS.some((p) => p.ip === bypassEdgeInput.trim()) ? bypassEdgeInput.trim() : 'custom'}
              onChange={(e) => {
                const val = e.target.value;
                if (val === 'custom') {
                  if (TG_WS_EDGE_PRESETS.some((p) => p.ip === bypassEdgeInput.trim())) {
                    setBypassEdgeInput('');
                  }
                } else {
                  setBypassEdgeInput(val);
                  void handleSaveBypassIp(val);
                }
              }}
            >
              {TG_WS_EDGE_PRESETS.map((preset) => (
                <option key={preset.ip} value={preset.ip}>{preset.label}</option>
              ))}
              <option value="custom">Custom IP...</option>
            </select>

            {!TG_WS_EDGE_PRESETS.some((p) => p.ip === bypassEdgeInput.trim()) && (
              <div className={styles.bypassEdgeRow}>
                <input
                  type="text"
                  className={styles.bypassEdgeInput}
                  placeholder={DEFAULT_TG_WS_EDGE_IP}
                  value={bypassEdgeInput}
                  onChange={(e) => setBypassEdgeInput(e.target.value)}
                />
                <button
                  type="button"
                  className={styles.bypassSmallBtn}
                  onClick={() => handleSaveBypassIp()}
                >
                  {getEthernetString(lang, 'EthernetActionSave')}
                </button>
                <button
                  type="button"
                  className={styles.bypassResetBtn}
                  onClick={() => {
                    setBypassEdgeInput(DEFAULT_TG_WS_EDGE_IP);
                    void handleSaveBypassIp(DEFAULT_TG_WS_EDGE_IP);
                  }}
                >
                  {getEthernetString(lang, 'BypassResetDefault')}
                </button>
              </div>
            )}
          </div>
        )}

        {bypassError && (
          <div className={buildClassName(styles.bypassHint, styles.fieldError)}>
            {bypassError}
          </div>
        )}
      </Island>

      <Island className={styles.sectionIsland}>
        <div className={styles.row} onClick={() => handleToggleProxyMaster(!proxyState.enabled)}>
          <div className={styles.titleGroup}>
            <span className={styles.titleText}>{getEthernetString(lang, 'ProxyUseInApp')}</span>
            <span className={styles.descText}>{getEthernetString(lang, 'ProxyUseInAppDesc')}</span>
          </div>
          <div onClick={(e) => e.stopPropagation()}>
            <Switcher
              id="proxy-master-switch"
              label={getEthernetString(lang, 'ProxyUseInApp')}
              checked={proxyState.enabled}
              onCheck={(val) => handleToggleProxyMaster(val)}
            />
          </div>
        </div>
      </Island>

      <Island className={styles.sectionIsland}>
        <div className={buildClassName(styles.row, styles.rowDisabled)}>
          <div className={styles.titleGroup}>
            <span className={styles.titleText}>{getEthernetString(lang, 'ProxySettings')}</span>
            <span className={styles.descText}>
              {proxyState.enabled && activeProxy
                ? `${activeProxy.name} (${activeProxy.server}:${activeProxy.port})`
                : getEthernetString(lang, 'ProxyDirect')}
            </span>
          </div>
        </div>

        {proxyState.enabled && (activeProto === 'mtproto' || activeProto === 'webproxy') && (
          <div className={styles.tunnelNotice}>
            {getEthernetString(lang, 'ProxyTunnelOnlyNote')}
          </div>
        )}

        {sortedProxies.length === 0 ? (
          <div className={styles.emptyHint}>
            {getEthernetString(lang, 'ProxyListEmpty')}
          </div>
        ) : (
          <div className={styles.proxyList}>
            {sortedProxies.map((p) => {
              const proto = normalizeProtocol(p.protocol);
              const isActiveItem = p.id === proxyState.activeProxyId;
              const ping = pings[p.id] !== undefined ? pings[p.id] : p.ping;
              const isTesting = testingPingId === p.id;
              const secTag = renderSecurityTag(p);

              return (
                <div
                  key={p.id}
                  className={buildClassName(styles.proxyItem, isActiveItem && styles.active)}
                  onClick={() => handleSetActiveProxy(p.id)}
                >
                  <div className={styles.proxyInfo}>
                    <span className={buildClassName(styles.proxyProtocolBadge, renderBadgeClass(proto))}>
                      {getProtocolLabel(proto)}
                    </span>
                    <div className={styles.proxyDetails}>
                      <span className={styles.proxyName}>
                        {p.name}
                        {secTag && <span className={styles.securityTag}>{secTag}</span>}
                      </span>
                      <span className={styles.proxyServer}>{p.server}:{p.port}{p.path || ''}</span>
                    </div>
                  </div>

                  <div className={styles.proxyActions}>
                    {ping !== undefined && (
                      <span
                        className={buildClassName(
                          styles.pingBadge,
                          ping > 0 && ping < 150 && styles.fast,
                          ping >= 150 && ping < 350 && styles.medium,
                          (ping >= 350 || ping === -1) && styles.slow,
                        )}
                      >
                        {ping === -1 ? 'Timeout' : `${ping}ms`}
                      </span>
                    )}

                    <button
                      type="button"
                      className={styles.iconBtn}
                      title={getEthernetString(lang, 'ProxyTestPing')}
                      onClick={(e) => handleTestProxyPing(e, p)}
                    >
                      <Icon name={isTesting ? 'stop' : 'play'} />
                    </button>

                    <button
                      type="button"
                      className={styles.iconBtn}
                      title={getEthernetString(lang, 'ProxyEdit')}
                      onClick={(e) => handleOpenEditModal(e, p)}
                    >
                      <Icon name="edit" />
                    </button>

                    <button
                      type="button"
                      className={buildClassName(styles.iconBtn, styles.deleteBtn)}
                      title={getEthernetString(lang, 'ProxyDelete')}
                      onClick={(e) => handleDeleteProxy(e, p.id)}
                    >
                      <Icon name="delete" />
                    </button>
                  </div>
                </div>
              );
            })}
          </div>
        )}

        <button
          type="button"
          className={styles.addProxyBtn}
          onClick={handleOpenAddModal}
        >
          <Icon name="add" />
          <span>{getEthernetString(lang, 'ProxyAdd')}</span>
        </button>
      </Island>

      <Modal
        isOpen={isModalOpen}
        onClose={() => setIsModalOpen(false)}
        title={editingProxyId ? getEthernetString(lang, 'ProxyEdit') : getEthernetString(lang, 'ProxyAdd')}
      >
        <div className={styles.modalTabs}>
          <button
            type="button"
            className={buildClassName(styles.modalTab, modalTab === 'link' && styles.active)}
            onClick={() => {
              setModalTab('link');
              setFormError(null);
            }}
          >
            {getEthernetString(lang, 'ProxyImportLink')}
          </button>
          <button
            type="button"
            className={buildClassName(styles.modalTab, modalTab === 'manual' && styles.active)}
            onClick={() => {
              setModalTab('manual');
              setFormError(null);
            }}
          >
            {getEthernetString(lang, 'ProxyManual')}
          </button>
        </div>

        {modalTab === 'link' && (
          <div className={styles.formGroup}>
            <label className={styles.formLabel}>{getEthernetString(lang, 'ProxyImportLink')}</label>
            <textarea
              className={styles.formTextarea}
              placeholder={getEthernetString(lang, 'ProxyLinkPlaceholder')}
              value={linkInput}
              onChange={(e) => setLinkInput(e.target.value)}
            />
          </div>
        )}

        {modalTab === 'manual' && (
          <div className={styles.formGroup}>
            <div className={styles.formRow}>
              <div>
                <label className={styles.formLabel}>{getEthernetString(lang, 'ProxyProtocol')}</label>
                <select
                  className={styles.formSelect}
                  value={formProtocol}
                  onChange={(e) => handleProtocolChange(e.target.value as ProxyProtocol)}
                >
                  <option value="mtproto">MTProto</option>
                  <option value="webproxy">WEB</option>
                  <option value="socks5">SOCKS5</option>
                  <option value="socks4">SOCKS4</option>
                  <option value="http">HTTP</option>
                  <option value="https">HTTPS</option>
                </select>
              </div>

              <div>
                <label className={styles.formLabel}>{getEthernetString(lang, 'ProxyName')}</label>
                <input
                  type="text"
                  className={styles.formInput}
                  placeholder={getEthernetString(lang, 'ProxyOptional')}
                  value={formName}
                  onChange={(e) => setFormName(e.target.value)}
                />
              </div>
            </div>

            <div className={styles.formRow}>
              <div>
                <label className={styles.formLabel}>{getEthernetString(lang, 'ProxyServer')}</label>
                <input
                  type="text"
                  className={styles.formInput}
                  placeholder="1.2.3.4 or example.com"
                  value={formServer}
                  onChange={(e) => setFormServer(e.target.value)}
                />
              </div>

              <div>
                <label className={styles.formLabel}>{getEthernetString(lang, 'ProxyPort')}</label>
                <input
                  type="number"
                  className={styles.formInput}
                  value={formPort}
                  onChange={(e) => setFormPort(Number(e.target.value))}
                />
              </div>
            </div>

            {(formProtocol === 'mtproto' || formProtocol === 'webproxy') ? (
              <>
                <div>
                  <label className={styles.formLabel}>
                    {getEthernetString(lang, 'ProxySecret')}
                    {formSecret.trim() && (
                      <span className={styles.securityTag}>
                        {secretMode === 'faketls' && getEthernetString(lang, 'ProxyModeFakeTls')}
                        {secretMode === 'padded' && getEthernetString(lang, 'ProxyModePadded')}
                        {secretMode === 'standard' && getEthernetString(lang, 'ProxyModeStandard')}
                        {secretMode === 'invalid' && getEthernetString(lang, 'ProxyModeInvalidSecret')}
                      </span>
                    )}
                  </label>
                  <div className={styles.secretInputRow}>
                    <input
                      type={showSecret ? 'text' : 'password'}
                      className={styles.formInput}
                      placeholder={formProtocol === 'mtproto'
                        ? getEthernetString(lang, 'ProxySecretPlaceholder')
                        : getEthernetString(lang, 'ProxyOptional')}
                      value={formSecret}
                      onChange={(e) => setFormSecret(e.target.value)}
                    />
                    <button
                      type="button"
                      className={styles.toggleSecretBtn}
                      onClick={() => setShowSecret((prev) => !prev)}
                      title={showSecret ? getEthernetString(lang, 'ProxyHideSecret') : getEthernetString(lang, 'ProxyShowSecret')}
                    >
                      {showSecret ? '•••' : 'abc'}
                    </button>
                  </div>
                  <div className={buildClassName(styles.fieldHint, secretMode === 'invalid' && styles.fieldError)}>
                    {formProtocol === 'mtproto'
                      ? getEthernetString(lang, 'ProxySecretHintMtproto')
                      : getEthernetString(lang, 'ProxySecretHintWeb')}
                  </div>
                </div>

                {formProtocol === 'webproxy' && (
                  <div>
                    <label className={styles.formLabel}>{getEthernetString(lang, 'ProxyPath')}</label>
                    <input
                      type="text"
                      className={styles.formInput}
                      placeholder={getEthernetString(lang, 'ProxyPathPlaceholder')}
                      value={formPath}
                      onChange={(e) => setFormPath(e.target.value)}
                    />
                  </div>
                )}
              </>
            ) : (
              <div className={styles.formRow}>
                <div>
                  <label className={styles.formLabel}>{getEthernetString(lang, 'ProxyUsername')}</label>
                  <input
                    type="text"
                    className={styles.formInput}
                    placeholder={getEthernetString(lang, 'ProxyOptional')}
                    value={formUsername}
                    onChange={(e) => setFormUsername(e.target.value)}
                  />
                </div>

                <div>
                  <label className={styles.formLabel}>{getEthernetString(lang, 'ProxyPassword')}</label>
                  <input
                    type="password"
                    className={styles.formInput}
                    placeholder={getEthernetString(lang, 'ProxyOptional')}
                    value={formPassword}
                    onChange={(e) => setFormPassword(e.target.value)}
                  />
                </div>
              </div>
            )}
          </div>
        )}

        {formError && (
          <div className={buildClassName(styles.fieldHint, styles.fieldError)}>
            {formError}
          </div>
        )}

        <div className={styles.modalActions}>
          <Button onClick={() => setIsModalOpen(false)} color="translucent">
            {lang('Cancel')}
          </Button>
          <Button onClick={handleSaveModal}>
            {getEthernetString(lang, 'EthernetActionSave')}
          </Button>
        </div>
      </Modal>
    </div>
  );
};

export default memo(SettingsEthernetNetwork);
