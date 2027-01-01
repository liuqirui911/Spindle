// @refresh reset
import { useCallback, useEffect, useRef, useState, type KeyboardEvent } from 'react';
import {
  Check,
  ChevronRight,
  FolderPlus,
  Play,
  Plus,
  RefreshCw,
  Save,
  ShieldAlert,
  ShieldCheck,
  SlidersHorizontal,
  Trash2,
  X,
} from 'lucide-react';
import {
  agentGetAutomationLogs,
  agentListAutomations,
  agentRunAutomationNow,
  agentSaveAutomation,
  agentSaveConfig,
  agentTestProvider,
  pickDirectoryDialog,
} from '../api';
import { AgentSelect, type AgentSelectOption } from './AgentSelect';
import { useI18n } from '../i18n';
import type {
  AgentApprovalPolicy,
  AgentAutomationLogEntry,
  AgentAutomationRule,
  AgentConfigView,
  AgentProviderKind,
  AgentProviderSaveInput,
  AgentProviderTestResult,
} from '../types';

interface AgentSettingsDialogProps {
  open: boolean;
  initialTab?: 'providers' | 'automations' | 'knowledge';
  config: AgentConfigView | null;
  onClose: () => void;
  onConfigSaved: (next: AgentConfigView) => void;
  onToast: (title: string, message?: string, tone?: 'info' | 'ok' | 'warn' | 'error') => void;
}

const PROVIDER_KIND_OPTIONS: AgentSelectOption[] = [
  { value: 'openai_compat', label: 'OpenAI 兼容', detail: 'DeepSeek / OneAPI 等' },
  { value: 'anthropic', label: 'Anthropic Messages', detail: 'Claude' },
  { value: 'gemini', label: 'Google Gemini' },
  { value: 'ollama', label: '本地 Ollama', detail: '免 Key' },
];

const APPROVAL_POLICY_OPTIONS: AgentSelectOption[] = [
  { value: 'ask_mutating', label: '默认：写入需确认', detail: '支持本会话记住写入确认；启动游戏始终确认' },
  { value: 'ask_all_writes', label: '严格：每次都必须确认', detail: '每次写入与启动游戏都需确认' },
  { value: 'auto_mutating', label: '快捷：写入自动执行', detail: '启动游戏仍始终确认' },
];

const DIALOG_TABS: { id: 'providers' | 'automations' | 'knowledge'; label: string }[] = [
  { id: 'providers', label: '模型' },
  { id: 'automations', label: '自动化' },
  { id: 'knowledge', label: '权限与知识' },
];

const PROVIDER_PRESETS: {
  id: string;
  label: string;
  kind: AgentProviderKind;
  baseUrl: string;
  model: string;
}[] = [
  {
    id: 'deepseek',
    label: 'DeepSeek',
    kind: 'openai_compat',
    baseUrl: 'https://api.deepseek.com/v1',
    model: 'deepseek-chat',
  },
  {
    id: 'openai',
    label: 'OpenAI',
    kind: 'openai_compat',
    baseUrl: 'https://api.openai.com/v1',
    model: 'gpt-4o-mini',
  },
  {
    id: 'siliconflow',
    label: 'SiliconFlow',
    kind: 'openai_compat',
    baseUrl: 'https://api.siliconflow.cn/v1',
    model: 'Qwen/Qwen2.5-72B-Instruct',
  },
  {
    id: 'anthropic',
    label: 'Claude',
    kind: 'anthropic',
    baseUrl: 'https://api.anthropic.com',
    model: 'claude-sonnet-4-20250514',
  },
  {
    id: 'gemini',
    label: 'Gemini',
    kind: 'gemini',
    baseUrl: 'https://generativelanguage.googleapis.com',
    model: 'gemini-2.5-flash',
  },
  {
    id: 'ollama',
    label: 'Ollama',
    kind: 'ollama',
    baseUrl: 'http://127.0.0.1:11434',
    model: 'qwen2.5:7b',
  },
];

function formatLogTime(ms: number): string {
  if (!ms) return '';
  const d = new Date(ms);
  const mm = String(d.getMonth() + 1).padStart(2, '0');
  const dd = String(d.getDate()).padStart(2, '0');
  const hh = String(d.getHours()).padStart(2, '0');
  const mi = String(d.getMinutes()).padStart(2, '0');
  return `${mm}-${dd} ${hh}:${mi}`;
}

interface EditableProvider extends AgentProviderSaveInput {
  hasApiKey: boolean;
  apiKeyMasked: string;
}

interface AgentConfigDraft {
  activeProviderId: string;
  providers: EditableProvider[];
  systemPrompt: string;
  knowledgeDirs: string[];
  allowWebKnowledge: boolean;
  approvalPolicy: AgentApprovalPolicy;
  maxToolSteps: number;
}

function draftSignature(draft: AgentConfigDraft): string {
  return JSON.stringify({
    activeProviderId: draft.activeProviderId,
    providers: draft.providers.map((p) => ({
      id: p.id,
      name: p.name,
      kind: p.kind,
      baseUrl: p.baseUrl,
      model: p.model,
      apiKey: p.apiKey ?? '',
      clearApiKey: Boolean(p.clearApiKey),
      temperature: p.temperature,
      maxTokens: p.maxTokens,
      enabled: p.enabled,
    })),
    systemPrompt: draft.systemPrompt,
    knowledgeDirs: draft.knowledgeDirs,
    allowWebKnowledge: draft.allowWebKnowledge,
    approvalPolicy: draft.approvalPolicy,
    maxToolSteps: draft.maxToolSteps,
  });
}

export function AgentSettingsDialog({
  open,
  initialTab = 'providers',
  config,
  onClose,
  onConfigSaved,
  onToast,
}: AgentSettingsDialogProps) {
  const { t } = useI18n();
  const dialogRef = useRef<HTMLDialogElement>(null);
  const tabRefs = useRef<Map<string, HTMLButtonElement | null>>(new Map());
  const baselineRef = useRef<string>('');
  const [activeTab, setActiveTab] = useState<'providers' | 'automations' | 'knowledge'>(initialTab);

  // Providers & knowledge draft state
  const [activeProviderId, setActiveProviderId] = useState<string>('openai-compat');
  const [providers, setProviders] = useState<EditableProvider[]>([]);
  const [selectedProviderId, setSelectedProviderId] = useState<string>('openai-compat');
  const [systemPrompt, setSystemPrompt] = useState<string>('');
  const [knowledgeDirs, setKnowledgeDirs] = useState<string[]>([]);
  const [allowWebKnowledge, setAllowWebKnowledge] = useState<boolean>(true);
  const [approvalPolicy, setApprovalPolicy] = useState<AgentApprovalPolicy>('ask_mutating');
  const [maxToolSteps, setMaxToolSteps] = useState<number>(8);
  const [savingConfig, setSavingConfig] = useState(false);

  const [testingId, setTestingId] = useState<string | null>(null);
  const [testResult, setTestResult] = useState<AgentProviderTestResult | null>(null);

  // Automations draft state
  const [rules, setRules] = useState<AgentAutomationRule[]>([]);
  const [logs, setLogs] = useState<AgentAutomationLogEntry[]>([]);
  const [runningRuleId, setRunningRuleId] = useState<string | null>(null);

  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog) return;
    if (open && !dialog.open) {
      dialog.showModal();
    } else if (!open && dialog.open) {
      dialog.close();
    }
  }, [open]);

  // Fallback light-dismiss for engines without closedby support
  useEffect(() => {
    const dialog = dialogRef.current;
    if (!dialog || 'closedBy' in HTMLDialogElement.prototype) return;

    const isOutside = (e: PointerEvent) => {
      const r = dialog.getBoundingClientRect();
      return e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom;
    };
    let pressedOutside = false;
    const onDown = (e: PointerEvent) => {
      pressedOutside = isOutside(e);
    };
    const onUp = (e: PointerEvent) => {
      if (pressedOutside && isOutside(e)) dialog.close();
      pressedOutside = false;
    };
    dialog.addEventListener('pointerdown', onDown);
    dialog.addEventListener('pointerup', onUp);
    return () => {
      dialog.removeEventListener('pointerdown', onDown);
      dialog.removeEventListener('pointerup', onUp);
    };
  }, []);

  const hydrateFromConfig = useCallback((cfg: AgentConfigView | null) => {
    if (!cfg) return;
    const nextProviders: EditableProvider[] = cfg.providers.map((p) => ({
      id: p.id,
      name: p.name,
      kind: p.kind,
      baseUrl: p.baseUrl,
      model: p.model,
      apiKey: '',
      clearApiKey: false,
      hasApiKey: p.hasApiKey,
      apiKeyMasked: p.apiKeyMasked,
      temperature: p.temperature,
      maxTokens: p.maxTokens,
      enabled: p.enabled,
    }));
    setActiveProviderId(cfg.activeProviderId);
    setProviders(nextProviders);
    setSelectedProviderId((prev) =>
      cfg.providers.some((p) => p.id === prev) ? prev : cfg.activeProviderId,
    );
    setSystemPrompt(cfg.systemPrompt);
    setKnowledgeDirs(cfg.knowledgeDirs);
    setAllowWebKnowledge(cfg.allowWebKnowledge);
    setApprovalPolicy(cfg.approvalPolicy);
    setMaxToolSteps(cfg.maxToolSteps);
    baselineRef.current = draftSignature({
      activeProviderId: cfg.activeProviderId,
      providers: nextProviders,
      systemPrompt: cfg.systemPrompt,
      knowledgeDirs: cfg.knowledgeDirs,
      allowWebKnowledge: cfg.allowWebKnowledge,
      approvalPolicy: cfg.approvalPolicy,
      maxToolSteps: cfg.maxToolSteps,
    });
  }, []);

  const refreshAutomations = useCallback(async () => {
    try {
      const [loadedRules, loadedLogs] = await Promise.all([
        agentListAutomations(),
        agentGetAutomationLogs(),
      ]);
      setRules(loadedRules);
      setLogs(loadedLogs);
    } catch (err) {
      onToast('读取自动化配置失败', String(err), 'error');
    }
  }, [onToast]);

  useEffect(() => {
    if (!open) return;
    setActiveTab(initialTab);
    setTestResult(null);
    hydrateFromConfig(config);
    void refreshAutomations();
  }, [open, initialTab, config, hydrateFromConfig, refreshAutomations]);

  const selectedProvider = providers.find((p) => p.id === selectedProviderId) ?? providers[0] ?? null;

  const draftDirty =
    baselineRef.current !== '' &&
    draftSignature({
      activeProviderId,
      providers,
      systemPrompt,
      knowledgeDirs,
      allowWebKnowledge,
      approvalPolicy,
      maxToolSteps,
    }) !== baselineRef.current;

  const updateSelectedProvider = (patch: Partial<EditableProvider>) => {
    if (!selectedProvider) return;
    setProviders((prev) =>
      prev.map((p) => (p.id === selectedProvider.id ? { ...p, ...patch } : p)),
    );
  };

  const handleSaveConfig = async () => {
    setSavingConfig(true);
    try {
      const saved = await agentSaveConfig({
        activeProviderId,
        providers: providers.map((p) => ({
          id: p.id,
          name: p.name,
          kind: p.kind,
          baseUrl: p.baseUrl,
          model: p.model,
          apiKey: p.apiKey || null,
          clearApiKey: Boolean(p.clearApiKey),
          temperature: Number(p.temperature) || 0.7,
          maxTokens: Number(p.maxTokens) || 2048,
          enabled: p.enabled,
        })),
        systemPrompt,
        knowledgeDirs,
        allowWebKnowledge,
        approvalPolicy,
        maxToolSteps: Math.min(16, Math.max(1, Number(maxToolSteps) || 8)),
      });
      onConfigSaved(saved);
      hydrateFromConfig(saved);
      onToast('已保存 Agent 配置', 'API Key 已通过 Windows DPAPI 加密保存', 'ok');
    } catch (err) {
      onToast('保存配置失败', String(err), 'error');
    } finally {
      setSavingConfig(false);
    }
  };

  const handleTestProvider = async () => {
    if (!selectedProvider) return;
    setTestingId(selectedProvider.id);
    setTestResult(null);
    try {
      const res = await agentTestProvider({
        id: selectedProvider.id,
        name: selectedProvider.name,
        kind: selectedProvider.kind,
        baseUrl: selectedProvider.baseUrl,
        model: selectedProvider.model,
        apiKey: selectedProvider.apiKey || null,
        clearApiKey: Boolean(selectedProvider.clearApiKey),
        temperature: selectedProvider.temperature,
        maxTokens: selectedProvider.maxTokens,
        enabled: selectedProvider.enabled,
      });
      setTestResult(res);
      onToast('连接测试通过', res.message, 'ok');
    } catch (err) {
      const msg = String(err);
      setTestResult({ ok: false, message: msg, latencyMs: 0, availableModels: [] });
      onToast('连接测试失败', msg, 'error');
    } finally {
      setTestingId(null);
    }
  };

  const handleAddProvider = () => {
    const id = `custom-${Date.now().toString(36)}`;
    const next: EditableProvider = {
      id,
      name: '自定义模型',
      kind: 'openai_compat',
      baseUrl: 'https://api.openai.com/v1',
      model: 'gpt-4o-mini',
      apiKey: '',
      clearApiKey: false,
      hasApiKey: false,
      apiKeyMasked: '',
      temperature: 0.7,
      maxTokens: 2048,
      enabled: true,
    };
    setProviders((prev) => [...prev, next]);
    setSelectedProviderId(id);
  };

  const handleSaveRule = async (rule: AgentAutomationRule) => {
    try {
      const updated = await agentSaveAutomation(rule);
      setRules((prev) => prev.map((r) => (r.id === updated.id ? updated : r)));
      onToast('已保存自动化规则', updated.name, 'ok');
    } catch (err) {
      onToast('保存规则失败', String(err), 'error');
    }
  };

  const handleRunRuleNow = async (ruleId: string) => {
    setRunningRuleId(ruleId);
    try {
      const entry = await agentRunAutomationNow(ruleId);
      onToast(
        entry.ok ? '任务已执行' : '任务执行失败',
        entry.summary,
        entry.ok ? 'ok' : 'warn',
      );
      await refreshAutomations();
    } catch (err) {
      onToast('执行任务失败', String(err), 'error');
    } finally {
      setRunningRuleId(null);
    }
  };

  const handleAddKnowledgeDir = async () => {
    const picked = await pickDirectoryDialog('选择本地攻略 / 文档目录');
    if (!picked) return;
    setKnowledgeDirs((prev) =>
      prev.some((d) => d.toLowerCase() === picked.toLowerCase()) ? prev : [...prev, picked],
    );
  };

  const handleTabKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const idx = DIALOG_TABS.findIndex((t) => t.id === activeTab);
    let nextIdx: number | null = null;
    if (e.key === 'ArrowRight') nextIdx = (idx + 1) % DIALOG_TABS.length;
    else if (e.key === 'ArrowLeft') nextIdx = (idx - 1 + DIALOG_TABS.length) % DIALOG_TABS.length;
    else if (e.key === 'Home') nextIdx = 0;
    else if (e.key === 'End') nextIdx = DIALOG_TABS.length - 1;
    if (nextIdx !== null) {
      e.preventDefault();
      const target = DIALOG_TABS[nextIdx].id;
      setActiveTab(target);
      tabRefs.current.get(target)?.focus();
    }
  };

  return (
    <dialog
      ref={dialogRef}
      className="mys-dialog agent-settings-dialog"
      aria-labelledby="agent-settings-title"
      {...({ closedby: 'any' } as Record<string, string>)}
      onClose={() => {
        if (dialogRef.current) dialogRef.current.returnValue = '';
        onClose();
      }}
    >
      <div className="mys-dialog-head">
        <div className="mys-dialog-title-group">
          <SlidersHorizontal size={16} />
          <h1 id="agent-settings-title">{t('agent.settings')}</h1>
        </div>
        <form method="dialog">
          <button type="submit" className="btn-ghost" aria-label={t('common.close')}>
            {t('common.close')}
          </button>
        </form>
      </div>

      <div
        role="tablist"
        aria-label="Agent 设置分类"
        className="agent-dialog-tabs"
        onKeyDown={handleTabKeyDown}
      >
        {DIALOG_TABS.map((t) => {
          const selected = activeTab === t.id;
          return (
            <button
              key={t.id}
              ref={(el) => {
                tabRefs.current.set(t.id, el);
              }}
              type="button"
              role="tab"
              id={`agent-dlg-tab-${t.id}`}
              aria-selected={selected}
              tabIndex={selected ? 0 : -1}
              className="agent-dialog-tab"
              onClick={() => setActiveTab(t.id)}
            >
              {t.label}
            </button>
          );
        })}
      </div>

      {config?.storageWarning ? (
        <div className="agent-storage-warn" role="status">
          <ShieldAlert size={13} />
          <span>{config.storageWarning}</span>
        </div>
      ) : null}

      <div
        role="tabpanel"
        aria-labelledby={`agent-dlg-tab-${activeTab}`}
        className="agent-dialog-body scroller"
      >
        {activeTab === 'providers' ? (
          <div className="agent-providers-grid">
            <aside className="agent-provider-rail">
              <div className="agent-provider-list">
                {providers.map((p) => {
                  const missingKey =
                    p.enabled && p.kind !== 'ollama' && (!p.hasApiKey || p.clearApiKey);
                  return (
                    <button
                      key={p.id}
                      type="button"
                      className={`agent-provider-item${selectedProvider?.id === p.id ? ' active' : ''}`}
                      onClick={() => {
                        setSelectedProviderId(p.id);
                        setTestResult(null);
                      }}
                    >
                      <div className="agent-provider-item-name">
                        <span>{p.name || p.id}</span>
                        {activeProviderId === p.id ? (
                          <span className="agent-active-badge">默认</span>
                        ) : missingKey ? (
                          <span className="agent-missing-badge">未配置 Key</span>
                        ) : null}
                      </div>
                      <div className="agent-provider-item-sub">
                        {p.kind} · {p.model || '未填模型'}
                      </div>
                    </button>
                  );
                })}
              </div>
              <button
                type="button"
                className="btn-secondary agent-add-provider"
                onClick={handleAddProvider}
              >
                <Plus size={13} />
                <span>添加模型</span>
              </button>
              <div className="agent-rail-note">
                默认模型用于新会话；在会话输入区切换模型只影响之后的请求。
              </div>
            </aside>

            {selectedProvider ? (
              <div className="agent-provider-form">
                <div className="agent-preset-row">
                  <span className="agent-field-label">快捷模板</span>
                  {PROVIDER_PRESETS.map((pr) => (
                    <button
                      key={pr.id}
                      type="button"
                      className="agent-chip"
                      onClick={() =>
                        updateSelectedProvider({
                          name: pr.label,
                          kind: pr.kind,
                          baseUrl: pr.baseUrl,
                          model: pr.model,
                        })
                      }
                    >
                      {pr.label}
                    </button>
                  ))}
                </div>

                <div className="agent-form-grid">
                  <label className="agent-field">
                    <span>显示名称</span>
                    <input
                      type="text"
                      className="input-box"
                      value={selectedProvider.name}
                      onChange={(e) => updateSelectedProvider({ name: e.target.value })}
                    />
                  </label>
                  <div className="agent-field">
                    <span>协议类型</span>
                    <AgentSelect
                      variant="field"
                      ariaLabel="协议类型"
                      value={selectedProvider.kind}
                      options={PROVIDER_KIND_OPTIONS}
                      onChange={(next) =>
                        updateSelectedProvider({ kind: next as AgentProviderKind })
                      }
                      align="start"
                    />
                  </div>
                </div>

                <div className="agent-form-grid">
                  <label className="agent-field">
                    <span>Base URL</span>
                    <input
                      type="url"
                      className="input-box mono"
                      value={selectedProvider.baseUrl}
                      onChange={(e) => updateSelectedProvider({ baseUrl: e.target.value })}
                      placeholder="https://api.deepseek.com/v1"
                    />
                  </label>
                  <label className="agent-field">
                    <span>模型名称</span>
                    <input
                      type="text"
                      className="input-box mono"
                      value={selectedProvider.model}
                      onChange={(e) => updateSelectedProvider({ model: e.target.value })}
                      placeholder="deepseek-chat"
                    />
                  </label>
                </div>

                <label className="agent-field">
                  <span>
                    API Key
                    {selectedProvider.hasApiKey && !selectedProvider.clearApiKey
                      ? `（已保存 ${selectedProvider.apiKeyMasked}）`
                      : ''}
                  </span>
                  <div className="agent-key-row">
                    <input
                      type="password"
                      className="input-box mono"
                      value={selectedProvider.apiKey ?? ''}
                      disabled={selectedProvider.kind === 'ollama'}
                      placeholder={
                        selectedProvider.kind === 'ollama'
                          ? 'Ollama 本地服务无需 API Key'
                          : selectedProvider.hasApiKey
                            ? '留空保留已加密密钥'
                            : '粘贴 API Key'
                      }
                      onChange={(e) =>
                        updateSelectedProvider({
                          apiKey: e.target.value,
                          clearApiKey: false,
                        })
                      }
                    />
                    {selectedProvider.hasApiKey ? (
                      <button
                        type="button"
                        className="btn-ghost danger mys-mini-btn"
                        onClick={() =>
                          updateSelectedProvider({
                            apiKey: '',
                            clearApiKey: true,
                            hasApiKey: false,
                            apiKeyMasked: '',
                          })
                        }
                      >
                        清除
                      </button>
                    ) : null}
                  </div>
                </label>

                <details className="agent-adv">
                  <summary>
                    <ChevronRight size={12} />
                    <span>
                      高级参数（Temperature {selectedProvider.temperature} · 最大输出{' '}
                      {selectedProvider.maxTokens} tokens）
                    </span>
                  </summary>
                  <div className="agent-form-grid agent-adv-grid">
                    <label className="agent-field">
                      <span>Temperature (0.0–2.0)</span>
                      <input
                        type="number"
                        min={0}
                        max={2}
                        step={0.1}
                        className="input-box tabular"
                        value={selectedProvider.temperature}
                        onChange={(e) =>
                          updateSelectedProvider({ temperature: Number(e.target.value) })
                        }
                      />
                    </label>
                    <label className="agent-field">
                      <span>最大输出 Tokens</span>
                      <input
                        type="number"
                        min={64}
                        max={32768}
                        step={128}
                        className="input-box tabular"
                        value={selectedProvider.maxTokens}
                        onChange={(e) =>
                          updateSelectedProvider({ maxTokens: Number(e.target.value) })
                        }
                      />
                    </label>
                  </div>
                </details>

                {testResult ? (
                  <div className={`agent-test-box${testResult.ok ? ' is-ok' : ' is-err'}`}>
                    <div className="agent-test-line">
                      <span className={testResult.ok ? 'ok' : 'err'}>
                        {testResult.ok ? <Check size={13} /> : <X size={13} />}
                      </span>
                      <span>{testResult.message}</span>
                      <span className="agent-test-lat">
                        {testResult.latencyMs ? `${testResult.latencyMs} ms` : ''}
                        {testResult.availableModels.length > 0
                          ? ` · ${testResult.availableModels.length} 个可用模型`
                          : ''}
                      </span>
                    </div>
                    {testResult.availableModels.length > 0 ? (
                      <div className="agent-model-chips">
                        {testResult.availableModels.slice(0, 12).map((m) => (
                          <button
                            key={m}
                            type="button"
                            className="agent-chip mono"
                            onClick={() => updateSelectedProvider({ model: m })}
                          >
                            {m}
                          </button>
                        ))}
                      </div>
                    ) : null}
                  </div>
                ) : null}

                <div className="agent-provider-actions">
                  <button
                    type="button"
                    className="btn-secondary"
                    disabled={activeProviderId === selectedProvider.id}
                    onClick={() => setActiveProviderId(selectedProvider.id)}
                  >
                    {activeProviderId === selectedProvider.id ? '已设为默认模型' : '设为默认模型'}
                  </button>
                  <button
                    type="button"
                    className="btn-secondary"
                    disabled={testingId !== null}
                    onClick={() => void handleTestProvider()}
                  >
                    <RefreshCw size={13} />
                    <span>{testingId === selectedProvider.id ? '测试中…' : '测试连通性'}</span>
                  </button>
                  <span className="spacer" />
                  <span className="agent-form-hint">模型服务地址仅保存在本机</span>
                </div>
              </div>
            ) : null}
          </div>
        ) : activeTab === 'automations' ? (
          <div className="agent-auto-wrap">
            <div className="agent-auto-hint">
              全部自动化规则默认关闭；开启后在启动器运行期间自动按时间或退游事件执行。
            </div>
            <div className="agent-auto-list">
              {rules.map((rule) => (
                <div key={rule.id} className="card agent-auto-card">
                  <div className="agent-auto-head">
                    <label className="gacha-full-toggle">
                      <input
                        type="checkbox"
                        checked={rule.enabled}
                        onChange={(e) =>
                          setRules((prev) =>
                            prev.map((r) =>
                              r.id === rule.id ? { ...r, enabled: e.target.checked } : r,
                            ),
                          )
                        }
                      />
                      <strong>{rule.name}</strong>
                    </label>
                    <div className="agent-auto-head-btns">
                      <button
                        type="button"
                        className="btn-secondary mys-mini-btn"
                        disabled={runningRuleId !== null}
                        onClick={() => void handleRunRuleNow(rule.id)}
                      >
                        <Play size={12} />
                        <span>{runningRuleId === rule.id ? '执行中…' : '立即执行'}</span>
                      </button>
                      <button
                        type="button"
                        className="btn-secondary mys-mini-btn"
                        onClick={() => void handleSaveRule(rule)}
                      >
                        保存规则
                      </button>
                    </div>
                  </div>

                  <div className="agent-auto-fields">
                    {rule.kind === 'daily_mys_sign_in' ||
                    rule.kind === 'scheduled_agent_brief' ? (
                      <label className="agent-field">
                        <span>每日时间（HH:MM）</span>
                        <input
                          type="text"
                          className="input-box mono"
                          value={rule.scheduleHhmm}
                          onChange={(e) =>
                            setRules((prev) =>
                              prev.map((r) =>
                                r.id === rule.id ? { ...r, scheduleHhmm: e.target.value } : r,
                              ),
                            )
                          }
                        />
                      </label>
                    ) : null}

                    {rule.kind === 'resin_threshold_alert' ? (
                      <>
                        <label className="agent-field">
                          <span>检查间隔（分钟）</span>
                          <input
                            type="number"
                            min={5}
                            max={1440}
                            className="input-box tabular"
                            value={rule.intervalMins}
                            onChange={(e) =>
                              setRules((prev) =>
                                prev.map((r) =>
                                  r.id === rule.id
                                    ? { ...r, intervalMins: Number(e.target.value) }
                                    : r,
                                ),
                              )
                            }
                          />
                        </label>
                        <label className="agent-field">
                          <span>树脂阈值（40–200）</span>
                          <input
                            type="number"
                            min={40}
                            max={200}
                            className="input-box tabular"
                            value={rule.resinThreshold}
                            onChange={(e) =>
                              setRules((prev) =>
                                prev.map((r) =>
                                  r.id === rule.id
                                    ? { ...r, resinThreshold: Number(e.target.value) }
                                    : r,
                                ),
                              )
                            }
                          />
                        </label>
                        <label className="agent-field">
                          <span>提醒冷却（分钟）</span>
                          <input
                            type="number"
                            min={10}
                            max={1440}
                            className="input-box tabular"
                            value={rule.cooldownMins}
                            onChange={(e) =>
                              setRules((prev) =>
                                prev.map((r) =>
                                  r.id === rule.id
                                    ? { ...r, cooldownMins: Number(e.target.value) }
                                    : r,
                                ),
                              )
                            }
                          />
                        </label>
                      </>
                    ) : null}

                    {rule.kind === 'scheduled_agent_brief' ? (
                      <label className="agent-field agent-field-wide">
                        <span>简报提示词</span>
                        <input
                          type="text"
                          className="input-box"
                          value={rule.prompt}
                          onChange={(e) =>
                            setRules((prev) =>
                              prev.map((r) =>
                                r.id === rule.id ? { ...r, prompt: e.target.value } : r,
                              ),
                            )
                          }
                        />
                      </label>
                    ) : null}
                  </div>

                  {rule.lastStatus ? (
                    <div className="agent-auto-last">
                      上次：{rule.lastStatus}
                      {rule.lastRunMs ? `（${formatLogTime(rule.lastRunMs)}）` : ''}
                    </div>
                  ) : null}
                </div>
              ))}
            </div>

            <div className="card agent-auto-logs">
              <div className="mys-section-title">最近执行记录（最多 200 条）</div>
              {logs.length === 0 ? (
                <div className="gacha-pool-empty">暂无执行记录</div>
              ) : (
                <div className="agent-log-list">
                  {logs.slice(0, 20).map((entry, idx) => (
                    <div key={`${entry.timestampMs}-${idx}`} className="agent-log-row">
                      <span className="mono">{formatLogTime(entry.timestampMs)}</span>
                      <span className={entry.ok ? 'agent-log-ok' : 'agent-log-err'}>
                        {entry.ok ? '成功' : '失败'}
                      </span>
                      <span className="agent-log-name">{entry.ruleName}</span>
                      <span className="agent-log-msg">{entry.summary}</span>
                    </div>
                  ))}
                </div>
              )}
            </div>
          </div>
        ) : (
          <div className="agent-knowledge-wrap">
            <div className="agent-form-grid">
              <div className="agent-field">
                <span>工具审批策略</span>
                <AgentSelect
                  variant="field"
                  ariaLabel="工具审批策略"
                  value={approvalPolicy}
                  options={APPROVAL_POLICY_OPTIONS}
                  onChange={(next) => setApprovalPolicy(next as AgentApprovalPolicy)}
                  align="start"
                />
              </div>
              <label className="agent-field">
                <span>单轮最大工具步数（1–16）</span>
                <input
                  type="number"
                  min={1}
                  max={16}
                  className="input-box tabular"
                  value={maxToolSteps}
                  onChange={(e) => setMaxToolSteps(Number(e.target.value))}
                />
              </label>
            </div>

            <label className="gacha-full-toggle">
              <input
                type="checkbox"
                checked={allowWebKnowledge}
                onChange={(e) => setAllowWebKnowledge(e.target.checked)}
              />
              <span>允许联网检索米游社攻略帖与观测枢百科摘要（严格白名单域名防 SSRF）</span>
            </label>

            <div className="card agent-dirs-card">
              <div className="mys-section-head">
                <span className="mys-section-title" style={{ marginBottom: 0 }}>
                  本地攻略 / 文档目录（自动附带公开 docs/，始终排除 research/）
                </span>
                <button
                  type="button"
                  className="btn-secondary mys-mini-btn"
                  onClick={() => void handleAddKnowledgeDir()}
                >
                  <FolderPlus size={13} />
                  <span>添加目录</span>
                </button>
              </div>
              {knowledgeDirs.length === 0 ? (
                <div className="gacha-pool-empty">未添加额外目录（默认仅检索项目公开 docs/）</div>
              ) : (
                <div className="agent-dir-list">
                  {knowledgeDirs.map((dir) => (
                    <div key={dir} className="agent-dir-row">
                      <span className="mono">{dir}</span>
                      <button
                        type="button"
                        className="btn-ghost danger mys-mini-btn"
                        aria-label={`移除目录 ${dir}`}
                        onClick={() => setKnowledgeDirs((prev) => prev.filter((d) => d !== dir))}
                      >
                        <Trash2 size={12} />
                      </button>
                    </div>
                  ))}
                </div>
              )}
            </div>

            <label className="agent-field">
              <span>系统提示词（System Prompt）</span>
              <textarea
                rows={5}
                className="input-box agent-textarea"
                value={systemPrompt}
                onChange={(e) => setSystemPrompt(e.target.value)}
              />
            </label>
          </div>
        )}
      </div>

      <div className="agent-dlg-foot">
        <span className="agent-dlg-note">
          <ShieldCheck size={13} />
          <span>API Key 与偏好经 Windows DPAPI 加密保存在本机</span>
        </span>
        <span className="agent-dlg-right">
          {draftDirty ? <span className="agent-dlg-dirty">有未保存的更改</span> : null}
          <button
            type="button"
            className={`btn-primary${draftDirty && !savingConfig ? '' : ' is-disabled'}`}
            disabled={savingConfig || !draftDirty}
            onClick={() => void handleSaveConfig()}
          >
            <Save size={13} />
            <span>{savingConfig ? '保存中…' : '保存更改'}</span>
          </button>
        </span>
      </div>
    </dialog>
  );
}
