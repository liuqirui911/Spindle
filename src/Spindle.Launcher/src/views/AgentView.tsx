// @refresh reset
import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from 'react';
import {
  Check,
  ChevronDown,
  ChevronRight,
  Circle,
  Clock,
  Copy,
  Eye,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  Search,
  Send,
  SlidersHorizontal,
  Square,
  Trash2,
  Wrench,
  X,
} from 'lucide-react';
import {
  agentCancelRun,
  agentCreateSession,
  agentDeleteSession,
  agentGetSession,
  agentListAutomations,
  agentListSessions,
  agentRenameSession,
  agentRespondApproval,
  agentSendMessage,
  agentSetReasoningEffort,
  onAgentStream,
} from '../api';
import {
  ModelEffortControl,
  reasoningEffortLabel,
  type ModelEffortOption,
} from '../components/ModelEffortControl';
import { tGlobal, useI18n } from '../i18n';
import type {
  AgentAutomationRule,
  AgentConfigView,
  AgentProviderSummary,
  AgentReasoningEffort,
  AgentSession,
  AgentSessionSummary,
  AgentStoredMessage,
  AgentStreamEvent,
  AgentToolRisk,
  AgentToolTraceItem,
} from '../types';

interface AgentViewProps {
  config: AgentConfigView | null;
  onOpenSettings: (tab?: 'providers' | 'automations' | 'knowledge') => void;
  onOpenExternalUrl: (url: string) => void;
  onToast: (title: string, message?: string, tone?: 'info' | 'ok' | 'warn' | 'error') => void;
}

interface PendingApprovalState {
  approvalId: string;
  toolCallId: string | null;
  toolName: string;
  risk: AgentToolRisk;
  summary: string;
  arguments: Record<string, unknown>;
  receivedAtMs: number;
}

interface StarterPrompt {
  domain: string;
  label: string;
  prompt: string;
  hint?: string;
}

const APPROVAL_TIMEOUT_MS = 120_000;

const STARTER_PROMPTS: StarterPrompt[] = [
  {
    domain: '状态',
    label: '检查启动器状态和最近日志',
    prompt: '检查当前启动器工作区状态和最近日志，看看有没有异常或需要优化的地方。',
  },
  {
    domain: 'Mod',
    label: '看看哪些 Mod 开着、当前配置是什么',
    prompt: '列出当前所有 Mod 与它们的配置值，看看哪些开着、有没有异常。',
  },
  {
    domain: '米游社',
    label: '查今天树脂、委托和签到',
    prompt: '查一下当前账号今天的原粹树脂、委托、探索派遣和每日签到状态。',
  },
  {
    domain: '祈愿',
    label: '分析角色池的垫抽和 50/50 不歪率',
    prompt: '读取我的祈愿记录统计，分析角色池的垫抽、均金与 50/50 不歪率。',
  },
  {
    domain: '自动化',
    label: '把每日签到改成 08:30 并开启',
    prompt: '把米游社每日签到自动化规则的时间改成 08:30 并启用。',
  },
  {
    domain: '攻略',
    label: '查一下芙宁娜的配队攻略',
    hint: '需联网',
    prompt: '帮我在米游社和观测枢查一下芙宁娜的核心机制与常见配队建议。',
  },
];

const APPROVAL_POLICY_TEXT: Record<string, string> = {
  ask_mutating: '写入前确认',
  ask_all_writes: '每次写入都确认',
  auto_mutating: '写入自动执行',
};

const TOOL_LABELS: Record<string, string> = {
  workspace_summary: '读取工作区状态',
  read_diagnostics: '读取日志',
  list_mods_and_config: '读取 Mod 与配置',
  update_mod_config: '修改 Mod 配置',
  update_loader_ui_config: '修改游戏内 Loader UI 配置',
  launch_game: '启动游戏',
  mys_list_accounts: '读取米游社账号',
  mys_get_realtime_status: '查询树脂与委托',
  mys_daily_sign_in: '执行米游社每日签到',
  gacha_get_summary: '读取祈愿统计',
  gacha_query_records: '检索祈愿记录',
  gacha_sync_now: '同步祈愿记录',
  search_local_docs: '检索本地文档',
  search_miyoushe_posts: '检索米游社帖子',
  fetch_wiki_summary: '检索观测枢百科',
  list_automations: '读取自动化规则',
  upsert_automation: '更新自动化规则',
};

function isProviderUsable(p: AgentProviderSummary): boolean {
  return p.enabled && (p.kind === 'ollama' || p.hasApiKey);
}

function pad2(value: number): string {
  return String(value).padStart(2, '0');
}

function formatClock(ms: number): string {
  if (!ms) return '--:--';
  const d = new Date(ms);
  return `${pad2(d.getHours())}:${pad2(d.getMinutes())}`;
}

function formatSessionTime(ms: number): string {
  if (!ms) return '';
  const d = new Date(ms);
  const now = new Date();
  const hm = `${pad2(d.getHours())}:${pad2(d.getMinutes())}`;
  if (d.toDateString() === now.toDateString()) return `今天 ${hm}`;
  const yesterday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
  if (d.toDateString() === yesterday.toDateString()) return `昨天 ${hm}`;
  return `${pad2(d.getMonth() + 1)}-${pad2(d.getDate())} ${hm}`;
}

function formatElapsed(totalSecs: number): string {
  const s = Math.max(0, Math.floor(totalSecs));
  return `${pad2(Math.floor(s / 60))}:${pad2(s % 60)}`;
}

function ruleShortName(rule: AgentAutomationRule): string {
  switch (rule.kind) {
    case 'daily_mys_sign_in':
      return '米游社签到';
    case 'resin_threshold_alert':
      return '树脂提醒';
    case 'post_game_exit_gacha_sync':
      return '抽卡同步';
    case 'scheduled_agent_brief':
      return '定时简报';
    default:
      return rule.name || '自动化';
  }
}

function nextAutomation(rules: AgentAutomationRule[]): { time: string; name: string } | null {
  const now = new Date();
  const nowMin = now.getHours() * 60 + now.getMinutes();
  let best: { mins: number; name: string } | null = null;
  for (const rule of rules) {
    if (!rule.enabled) continue;
    if (rule.kind !== 'daily_mys_sign_in' && rule.kind !== 'scheduled_agent_brief') continue;
    const match = /^(\d{1,2}):(\d{2})$/.exec(rule.scheduleHhmm || '');
    if (!match) continue;
    let mins = Math.min(1439, Number(match[1]) * 60 + Number(match[2]));
    if (mins <= nowMin) mins += 1440;
    if (!best || mins < best.mins) {
      best = { mins, name: ruleShortName(rule) };
    }
  }
  if (!best) return null;
  return {
    time: `${pad2(Math.floor((best.mins % 1440) / 60))}:${pad2(best.mins % 60)}`,
    name: best.name,
  };
}

function toolLabel(trace: AgentToolTraceItem): string {
  const summary = trace.summary?.trim();
  if (summary) return summary;
  return TOOL_LABELS[trace.name] ?? trace.name;
}

function toolIcon(name: string): typeof Eye {
  if (name === 'launch_game') return Play;
  if (
    name === 'update_mod_config' ||
    name === 'update_loader_ui_config' ||
    name === 'mys_daily_sign_in' ||
    name === 'gacha_sync_now' ||
    name === 'upsert_automation'
  ) {
    return Pencil;
  }
  if (TOOL_LABELS[name]) return Eye;
  return Wrench;
}

function resultErrorText(result: unknown): string | null {
  if (!result || typeof result !== 'object') return null;
  const record = result as Record<string, unknown>;
  for (const key of ['error', 'message']) {
    const value = record[key];
    if (typeof value === 'string' && value.trim()) return value.trim();
  }
  return null;
}

function formatArgValue(value: unknown): string {
  if (value === null || value === undefined) return '—';
  if (typeof value === 'boolean') return value ? '是' : '否';
  if (typeof value === 'string') return value.length > 96 ? `${value.slice(0, 96)}…` : value;
  if (typeof value === 'number' || typeof value === 'bigint') return String(value);
  try {
    const raw = JSON.stringify(value);
    return raw.length > 96 ? `${raw.slice(0, 96)}…` : raw;
  } catch {
    return String(value);
  }
}

function approvalRows(
  toolName: string,
  args: Record<string, unknown>,
): Array<[string, string]> | null {
  const rows: Array<[string, string]> = [];
  const add = (key: string, value: unknown) => {
    if (value === undefined || value === null || value === '') return;
    rows.push([key, formatArgValue(value)]);
  };
  switch (toolName) {
    case 'update_mod_config': {
      add('mod_id', args.mod_id);
      const updates = args.updates;
      if (updates && typeof updates === 'object' && !Array.isArray(updates)) {
        const entries = Object.entries(updates as Record<string, unknown>);
        if (entries.length === 0) add('updates', '（空）');
        for (const [key, value] of entries) {
          rows.push([`updates.${key}`, formatArgValue(value)]);
        }
      } else {
        add('updates', updates);
      }
      return rows.length > 0 ? rows : null;
    }
    case 'update_loader_ui_config':
      add('toggle', args.toggle);
      add('scale', args.scale === undefined || args.scale === null ? undefined : `${formatArgValue(args.scale)}%`);
      add('hide_uid', args.hide_uid);
      return rows;
    case 'launch_game':
      return [['inject', args.inject === false ? '纯净启动' : '注入启动']];
    case 'read_diagnostics':
      return [
        [
          'log_lines',
          args.log_lines === undefined || args.log_lines === null
            ? '60 行（默认）'
            : `${formatArgValue(args.log_lines)} 行`,
        ],
      ];
    case 'mys_get_realtime_status':
    case 'mys_daily_sign_in':
      return [['account_id', args.account_id ? formatArgValue(args.account_id) : '当前激活账号']];
    case 'gacha_get_summary':
      return [['uid', args.uid ? formatArgValue(args.uid) : '当前激活 UID']];
    case 'gacha_query_records':
      add('uid', args.uid);
      add('pool_type', args.pool_type);
      add('rank_type', args.rank_type);
      add('search', args.search);
      add('page', args.page);
      add('page_size', args.page_size);
      return rows;
    case 'gacha_sync_now':
      add('source', args.source ?? 'miyoushe');
      add('account_id', args.account_id);
      add('full_refresh', args.full_refresh);
      return rows;
    case 'search_local_docs':
    case 'search_miyoushe_posts':
    case 'fetch_wiki_summary':
      add('query', args.query);
      add('limit', args.limit);
      return rows;
    case 'upsert_automation':
      for (const key of [
        'id',
        'name',
        'enabled',
        'schedule_hhmm',
        'interval_mins',
        'resin_threshold',
        'cooldown_mins',
        'prompt',
      ]) {
        add(key, args[key]);
      }
      return rows;
    default:
      return null;
  }
}

function renderInline(text: string, onOpenExternalUrl: (url: string) => void): ReactNode[] {
  const parts: ReactNode[] = [];
  const tokenRe = /(`[^`]+`|\*\*[^*]+\*\*|\[[^\]]+\]\(https?:\/\/[^)]+\))/g;
  let last = 0;
  let m: RegExpExecArray | null;
  let key = 0;
  while ((m = tokenRe.exec(text)) !== null) {
    if (m.index > last) {
      parts.push(text.slice(last, m.index));
    }
    const tok = m[0];
    if (tok.startsWith('`') && tok.endsWith('`')) {
      parts.push(
        <code key={key++} className="agent-inline-code mono">
          {tok.slice(1, -1)}
        </code>,
      );
    } else if (tok.startsWith('**') && tok.endsWith('**')) {
      parts.push(<strong key={key++}>{tok.slice(2, -2)}</strong>);
    } else {
      const linkMatch = /^\[([^\]]+)\]\((https?:\/\/[^)]+)\)$/.exec(tok);
      if (linkMatch) {
        const [, label, href] = linkMatch;
        parts.push(
          <a
            key={key++}
            href={href}
            className="agent-link"
            onClick={(e) => {
              e.preventDefault();
              onOpenExternalUrl(href);
            }}
          >
            {label}
          </a>,
        );
      } else {
        parts.push(tok);
      }
    }
    last = m.index + tok.length;
  }
  if (last < text.length) parts.push(text.slice(last));
  return parts;
}

function isTableSeparator(line: string): boolean {
  const trimmed = line.trim();
  if (!trimmed.includes('|') || !trimmed.includes('-')) return false;
  return /^\|?\s*:?-{2,}:?\s*(?:\|\s*:?-{2,}:?\s*)+\|?$/.test(trimmed);
}

function splitTableRow(line: string): string[] {
  let trimmed = line.trim();
  if (trimmed.startsWith('|')) trimmed = trimmed.slice(1);
  if (trimmed.endsWith('|')) trimmed = trimmed.slice(0, -1);
  return trimmed.split('|').map((cell) => cell.trim());
}

function isTableStart(lines: string[], index: number): boolean {
  return (
    index + 1 < lines.length &&
    lines[index].includes('|') &&
    isTableSeparator(lines[index + 1])
  );
}

function isSpecialBlockStart(lines: string[], index: number): boolean {
  const trimmed = lines[index].trim();
  if (!trimmed) return true;
  if (trimmed.startsWith('```')) return true;
  if (/^#{1,6}\s+/.test(trimmed)) return true;
  if (/^([-*_])(?:\s*\1){2,}$/.test(trimmed)) return true;
  if (/^>\s?/.test(trimmed)) return true;
  if (/^[-*+]\s+/.test(trimmed) || /^\d+[.)]\s+/.test(trimmed)) return true;
  return isTableStart(lines, index);
}

function MarkdownText({
  text,
  onOpenExternalUrl,
}: {
  text: string;
  onOpenExternalUrl: (url: string) => void;
}) {
  if (!text) return null;
  const blocks: ReactNode[] = [];
  const lines = text.split('\n');
  let i = 0;
  let key = 0;

  while (i < lines.length) {
    const trimmed = lines[i].trim();

    if (!trimmed) {
      i++;
      continue;
    }

    if (trimmed.startsWith('```')) {
      const lang = trimmed.slice(3).trim();
      const codeLines: string[] = [];
      i++;
      while (i < lines.length && !lines[i].trim().startsWith('```')) {
        codeLines.push(lines[i]);
        i++;
      }
      if (i < lines.length) i++;
      const codeText = codeLines.join('\n');
      blocks.push(
        <div key={key++} className="agent-code-shell">
          <div className="agent-code-head">
            <span className="agent-code-lang">{lang || 'code'}</span>
            <CopyButton text={codeText} />
          </div>
          <pre className="agent-code-block mono">
            <code>{codeText}</code>
          </pre>
        </div>,
      );
      continue;
    }

    const heading = /^(#{1,6})\s+(.*?)\s*#*$/.exec(trimmed);
    if (heading) {
      const level = Math.min(4, heading[1].length);
      blocks.push(
        <div key={key++} className={`agent-md-h agent-md-h${level}`}>
          {renderInline(heading[2], onOpenExternalUrl)}
        </div>,
      );
      i++;
      continue;
    }

    if (/^([-*_])(?:\s*\1){2,}$/.test(trimmed)) {
      blocks.push(<hr key={key++} className="agent-md-hr" />);
      i++;
      continue;
    }

    if (/^>\s?/.test(trimmed)) {
      const quoteLines: string[] = [];
      while (i < lines.length && /^\s*>\s?/.test(lines[i])) {
        quoteLines.push(lines[i].replace(/^\s*>\s?/, ''));
        i++;
      }
      blocks.push(
        <blockquote key={key++} className="agent-md-quote">
          {quoteLines.map((ql, qi) =>
            ql.trim() ? <p key={qi}>{renderInline(ql, onOpenExternalUrl)}</p> : null,
          )}
        </blockquote>,
      );
      continue;
    }

    if (/^[-*+]\s+/.test(trimmed) || /^\d+[.)]\s+/.test(trimmed)) {
      const ordered = /^\d+[.)]\s+/.test(trimmed);
      const itemRe = ordered ? /^\d+[.)]\s+/ : /^[-*+]\s+/;
      const items: string[] = [];
      while (i < lines.length && itemRe.test(lines[i].trim())) {
        items.push(lines[i].trim().replace(itemRe, ''));
        i++;
      }
      const ListTag = ordered ? 'ol' : 'ul';
      blocks.push(
        <ListTag key={key++} className="agent-md-list">
          {items.map((item, idx) => {
            const task = /^\[( |x|X)\]\s+(.*)$/.exec(item);
            const taskDone = task ? Boolean(task[1].trim()) : false;
            return (
              <li key={idx} className={task ? 'agent-md-task-item' : undefined}>
                {task ? (
                  <span className={`agent-md-task${taskDone ? ' done' : ''}`} aria-hidden="true">
                    {taskDone ? <Check size={10} /> : null}
                  </span>
                ) : null}
                {renderInline(task ? task[2] : item, onOpenExternalUrl)}
              </li>
            );
          })}
        </ListTag>,
      );
      continue;
    }

    if (isTableStart(lines, i)) {
      const header = splitTableRow(lines[i]);
      const aligns = splitTableRow(lines[i + 1]).map((cell) => {
        const left = cell.startsWith(':');
        const right = cell.endsWith(':');
        if (left && right) return 'center';
        if (right) return 'right';
        return 'left';
      });
      i += 2;
      const rows: string[][] = [];
      while (i < lines.length && lines[i].trim() && lines[i].includes('|')) {
        rows.push(splitTableRow(lines[i]));
        i++;
      }
      blocks.push(
        <div key={key++} className="agent-md-table-wrap">
          <table className="agent-md-table">
            <thead>
              <tr>
                {header.map((cell, ci) => (
                  <th key={ci} style={aligns[ci] ? { textAlign: aligns[ci] } : undefined}>
                    {renderInline(cell, onOpenExternalUrl)}
                  </th>
                ))}
              </tr>
            </thead>
            {rows.length > 0 ? (
              <tbody>
                {rows.map((row, ri) => (
                  <tr key={ri}>
                    {header.map((_, ci) => (
                      <td key={ci} style={aligns[ci] ? { textAlign: aligns[ci] } : undefined}>
                        {renderInline(row[ci] ?? '', onOpenExternalUrl)}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            ) : null}
          </table>
        </div>,
      );
      continue;
    }

    const paraLines: string[] = [];
    while (i < lines.length && lines[i].trim() && !isSpecialBlockStart(lines, i)) {
      paraLines.push(lines[i]);
      i++;
    }
    blocks.push(
      <p key={key++} className="agent-md-p">
        {renderInline(paraLines.join('\n'), onOpenExternalUrl)}
      </p>,
    );
  }

  return <div className="agent-markdown">{blocks}</div>;
}

function CopyButton({ text }: { text: string }) {
  const [copied, setCopied] = useState(false);
  const timerRef = useRef<number | null>(null);
  useEffect(
    () => () => {
      if (timerRef.current !== null) window.clearTimeout(timerRef.current);
    },
    [],
  );
  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      if (timerRef.current !== null) window.clearTimeout(timerRef.current);
      timerRef.current = window.setTimeout(() => setCopied(false), 1500);
    } catch {
      setCopied(false);
    }
  };
  return (
    <button
      type="button"
      className={`agent-copy-btn${copied ? ' copied' : ''}`}
      onClick={() => void handleCopy()}
    >
      {copied ? <Check size={12} /> : <Copy size={12} />}
      <span>{copied ? '已复制' : '复制'}</span>
    </button>
  );
}

type TraceState = 'done' | 'err' | 'wait' | 'run' | 'stopped';

function ToolTraceRow({
  trace,
  waiting = false,
  stopped = false,
}: {
  trace: AgentToolTraceItem;
  waiting?: boolean;
  stopped?: boolean;
}) {
  const [expanded, setExpanded] = useState(false);
  const autoOpenedRef = useRef(false);

  useEffect(() => {
    if (!autoOpenedRef.current && trace.ok === false) {
      autoOpenedRef.current = true;
      setExpanded(true);
    }
  }, [trace.ok]);

  const state: TraceState =
    trace.ok === true
      ? 'done'
      : trace.ok === false
        ? 'err'
        : waiting
          ? 'wait'
          : stopped
            ? 'stopped'
            : 'run';

  const Icon = toolIcon(trace.name);
  const errorText = trace.ok === false ? resultErrorText(trace.result) : null;
  const cleanedError = errorText
    ? errorText.replace(/^(?:工具执行失败|执行失败|调用失败)[：:]\s*/, '')
    : null;
  const shortError =
    cleanedError && cleanedError.length > 22 ? `${cleanedError.slice(0, 22)}…` : cleanedError;
  const statusText =
    state === 'done'
      ? '已完成'
      : state === 'err'
        ? shortError
          ? `失败 · ${shortError}`
          : '失败'
        : state === 'wait'
          ? '等待确认'
          : state === 'stopped'
            ? '已中止'
            : '执行中';

  let resultText: string | null = null;
  if (trace.result !== undefined) {
    if (trace.ok === false && errorText) {
      resultText = errorText;
    } else {
      try {
        const raw = JSON.stringify(trace.result, null, 2);
        resultText = raw.length > 2000 ? `${raw.slice(0, 2000)}…` : raw;
      } catch {
        resultText = String(trace.result);
      }
    }
  }

  return (
    <div className={`agent-tool-item is-${state}`}>
      <button
        type="button"
        className={`agent-tool-row is-${state}`}
        aria-expanded={expanded}
        onClick={() => setExpanded((v) => !v)}
      >
        <span className="t-ic">
          <Icon size={14} />
        </span>
        <span className="t-label">{toolLabel(trace)}</span>
        <span className="t-status">
          {state === 'done' ? (
            <span className="t-check">
              <Check size={12} />
            </span>
          ) : null}
          {state === 'err' || state === 'stopped' ? <X size={12} /> : null}
          {state === 'wait' ? <Clock size={12} /> : null}
          {state === 'run' ? <Circle size={12} /> : null}
          <span>{statusText}</span>
        </span>
        <span className="t-chev">
          {expanded ? <ChevronDown size={12} /> : <ChevronRight size={12} />}
        </span>
      </button>
      {expanded ? (
        <div className="agent-tool-detail mono">
          <div>
            <span className="td-tag">tool</span>
            {'  '}
            {trace.name}
          </div>
          <div>
            <span className="td-tag">args</span>
            {'  '}
            {JSON.stringify(trace.arguments ?? {})}
          </div>
          {resultText !== null ? (
            <div>
              <span className="td-tag">结果</span>
              {'  '}
              <span className={trace.ok === false ? 'td-err' : undefined}>{resultText}</span>
            </div>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}

function ApprovalSignoff({
  approval,
  remainingSecs,
  remember,
  onRememberChange,
  onApprove,
  onReject,
  containerRef,
}: {
  approval: PendingApprovalState;
  remainingSecs: number;
  remember: boolean;
  onRememberChange: (next: boolean) => void;
  onApprove: () => void;
  onReject: () => void;
  containerRef: RefObject<HTMLDivElement | null>;
}) {
  const rows = approvalRows(approval.toolName, approval.arguments);
  const isAction = approval.risk === 'action';
  return (
    <div ref={containerRef} className="agent-signoff" data-risk={approval.risk} role="alert">
      <div className="signoff-head">
        <span className="signoff-title">需要确认</span>
        <span className={`tag ${isAction ? 'err' : 'warn'}`}>{isAction ? '启动游戏' : '写入'}</span>
        <span className="signoff-count mono">{remainingSecs} 秒后自动拒绝</span>
      </div>
      <div className="signoff-summary">{approval.summary}</div>
      {rows === null ? (
        <pre className="signoff-json mono">{JSON.stringify(approval.arguments, null, 2)}</pre>
      ) : rows.length > 0 ? (
        <div className="kv-table">
          {rows.map(([key, value]) => (
            <div key={key} className="kv-row">
              <span className="kv-key mono">{key}</span>
              <span className="kv-val mono" title={value}>
                {value}
              </span>
            </div>
          ))}
        </div>
      ) : null}
      <div className="signoff-note">
        {isAction
          ? '将启动原神（YuanShen.exe）；无论审批策略如何，都必须确认。'
          : '写入本机配置，游戏下次读取时生效；审批超时后本步骤按失败处理。'}
      </div>
      <div className="signoff-foot">
        {approval.risk === 'mutating' ? (
          <label className="signoff-remember">
            <input
              type="checkbox"
              checked={remember}
              onChange={(e) => onRememberChange(e.target.checked)}
            />
            <span>本会话内自动允许写入（启动游戏除外）</span>
          </label>
        ) : (
          <span />
        )}
        <div className="signoff-actions">
          <button type="button" className="btn-ghost danger" onClick={onReject}>
            {tGlobal('agent.deny')}
          </button>
          <button
            type="button"
            className={isAction ? 'btn-secondary' : 'btn-primary'}
            onClick={onApprove}
          >
            {tGlobal('agent.approve')}
          </button>
        </div>
      </div>
    </div>
  );
}

export function AgentView({
  config,
  onOpenSettings,
  onOpenExternalUrl,
  onToast,
}: AgentViewProps) {
  const { t } = useI18n();
  const [sessions, setSessions] = useState<AgentSessionSummary[]>([]);
  const [activeSession, setActiveSession] = useState<AgentSession | null>(null);
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [allConfirmDeleteId, setAllConfirmDeleteId] = useState<string | null>(null);
  const [allPanelOpen, setAllPanelOpen] = useState(false);
  const [sessionQuery, setSessionQuery] = useState('');
  const [renamingId, setRenamingId] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState('');
  const [renameSaving, setRenameSaving] = useState(false);

  const [selectedProviderId, setSelectedProviderId] = useState('');
  const [reasoningEffort, setReasoningEffort] = useState<AgentReasoningEffort>('medium');
  const [inputText, setInputText] = useState('');
  const [streaming, setStreaming] = useState(false);
  const [streamStopped, setStreamStopped] = useState(false);
  const [activeRunId, setActiveRunId] = useState<string | null>(null);
  const [streamContent, setStreamContent] = useState('');
  const [streamTools, setStreamTools] = useState<AgentToolTraceItem[]>([]);
  const [pendingApproval, setPendingApproval] = useState<PendingApprovalState | null>(null);
  const [rememberMutating, setRememberMutating] = useState(false);
  const [runStartedAt, setRunStartedAt] = useState<number | null>(null);
  const [nowMs, setNowMs] = useState(() => Date.now());
  const [automations, setAutomations] = useState<AgentAutomationRule[] | null>(null);

  const scrollerRef = useRef<HTMLDivElement>(null);
  const textareaRef = useRef<HTMLTextAreaElement>(null);
  const approvalRef = useRef<HTMLDivElement>(null);
  const activeRunIdRef = useRef<string | null>(null);
  const runSessionIdRef = useRef<string | null>(null);
  const stickToBottomRef = useRef(true);
  const cancelledRef = useRef(false);
  const autoRejectedRef = useRef<string | null>(null);
  const renameInputRef = useRef<HTMLInputElement>(null);
  const renameClosedRef = useRef(false);

  const providers = useMemo(() => config?.providers ?? [], [config]);
  const usableProviders = providers.filter(isProviderUsable);
  const selectedProvider = providers.find((p) => p.id === selectedProviderId) ?? null;
  const effectiveProvider =
    selectedProvider && isProviderUsable(selectedProvider)
      ? selectedProvider
      : (usableProviders.find((p) => p.id === config?.activeProviderId) ??
        usableProviders[0] ??
        null);
  const hasUsableModel = effectiveProvider !== null;
  const modelLabel = effectiveProvider?.model ?? '未配置模型';
  const modelOptions = useMemo<ModelEffortOption[]>(
    () =>
      providers.map((p) => {
        const usable = isProviderUsable(p);
        const isOllama = p.kind === 'ollama';
        return {
          value: p.id,
          label: p.name,
          detail: p.model,
          dot: usable ? 'ok' : isOllama ? 'off' : 'warn',
          disabled: !usable,
          badge: usable ? undefined : isOllama ? '已停用' : '未配置 Key',
          badgeTone: usable ? undefined : isOllama ? 'muted' : 'warn',
        };
      }),
    [providers],
  );
  const approvalPolicyText =
    APPROVAL_POLICY_TEXT[config?.approvalPolicy ?? 'ask_mutating'] ?? '写入前确认';

  useEffect(() => {
    if (!activeSession) return;
    setReasoningEffort(activeSession.reasoningEffort ?? 'medium');
    // Hydrate the slider when switching conversations; edits inside a conversation stay local.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [activeSession?.id]);

  useEffect(() => {
    if (!config) return;
    setSelectedProviderId((prev) => {
      const current = config.providers.find((p) => p.id === prev);
      if (current && isProviderUsable(current)) return prev;
      const active = config.providers.find((p) => p.id === config.activeProviderId);
      if (active && isProviderUsable(active)) return active.id;
      const first = config.providers.find(isProviderUsable);
      return first ? first.id : prev || config.activeProviderId;
    });
  }, [config]);

  const refreshSessions = useCallback(async () => {
    try {
      const list = await agentListSessions();
      setSessions(list);
      return list;
    } catch {
      return [];
    }
  }, []);

  const startRename = useCallback(
    (session: AgentSessionSummary) => {
      if (streaming) return;
      renameClosedRef.current = false;
      setConfirmDeleteId(null);
      setAllConfirmDeleteId(null);
      setRenamingId(session.id);
      setRenameDraft(session.title || '新会话');
      window.requestAnimationFrame(() => {
        const el = renameInputRef.current;
        if (!el) return;
        el.focus();
        el.select();
      });
    },
    [streaming],
  );

  const cancelRename = useCallback(() => {
    renameClosedRef.current = true;
    setRenamingId(null);
    setRenameDraft('');
    setRenameSaving(false);
  }, []);

  const commitRename = useCallback(async () => {
    if (!renamingId || renameClosedRef.current || renameSaving) return;
    const next = renameDraft.trim().replace(/\s+/g, ' ');
    const current =
      sessions.find((s) => s.id === renamingId)?.title ??
      (activeSession?.id === renamingId ? activeSession.title : '');
    if (!next) {
      onToast('重命名失败', '会话标题不能为空', 'warn');
      renameInputRef.current?.focus();
      return;
    }
    if (next === current) {
      cancelRename();
      return;
    }
    renameClosedRef.current = true;
    setRenameSaving(true);
    try {
      const updated = await agentRenameSession(renamingId, next);
      setSessions((prev) =>
        prev.map((s) => (s.id === updated.id ? { ...s, title: updated.title } : s)),
      );
      setActiveSession((cur) =>
        cur && cur.id === updated.id ? { ...cur, title: updated.title } : cur,
      );
      setRenamingId(null);
      setRenameDraft('');
    } catch (err) {
      renameClosedRef.current = false;
      onToast('重命名失败', String(err), 'error');
      window.requestAnimationFrame(() => {
        const el = renameInputRef.current;
        if (!el) return;
        el.focus();
        el.select();
      });
    } finally {
      setRenameSaving(false);
    }
  }, [renamingId, renameDraft, renameSaving, sessions, activeSession, onToast, cancelRename]);

  useEffect(() => {
    void refreshSessions().then((list) => {
      if (list.length > 0) {
        void agentGetSession(list[0].id)
          .then((s) => setActiveSession(s))
          .catch(() => {});
      }
    });
    // Only hydrate once on mount; later refreshes are triggered by user actions.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [refreshSessions]);

  useEffect(() => {
    let disposed = false;
    agentListAutomations()
      .then((list) => {
        if (!disposed) setAutomations(list);
      })
      .catch(() => {
        if (!disposed) setAutomations(null);
      });
    return () => {
      disposed = true;
    };
  }, [config]);

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void onAgentStream((ev: AgentStreamEvent) => {
      const currentRun = activeRunIdRef.current;
      if (!currentRun || ev.runId !== currentRun) return;
      const runSessionId = runSessionIdRef.current;
      if (runSessionId && ev.sessionId && ev.sessionId !== runSessionId) return;

      if (ev.kind === 'delta' && ev.text) {
        setStreamContent((prev) => prev + ev.text);
      } else if (ev.kind === 'tool_call' && ev.toolCallId && ev.toolName) {
        const callId = ev.toolCallId;
        const name = ev.toolName;
        setStreamTools((prev) => [
          ...prev,
          {
            id: callId,
            name,
            arguments: ev.toolArgs ?? {},
            summary: ev.summary ?? null,
            ok: null,
          },
        ]);
      } else if (ev.kind === 'tool_approval_required' && ev.approvalId && ev.toolName) {
        const callId = ev.toolCallId ?? null;
        setRememberMutating(false);
        setPendingApproval({
          approvalId: ev.approvalId,
          toolCallId: callId,
          toolName: ev.toolName,
          risk: ev.risk ?? 'mutating',
          summary: ev.summary ?? ev.toolName,
          arguments: ev.toolArgs ?? {},
          receivedAtMs: Date.now(),
        });
      } else if (ev.kind === 'tool_result' && ev.toolCallId) {
        const resultId = ev.toolCallId;
        setPendingApproval((cur) => (cur && cur.toolCallId === resultId ? null : cur));
        setStreamTools((prev) =>
          prev.map((t) =>
            t.id === resultId ? { ...t, result: ev.toolResult, ok: ev.toolOk ?? true } : t,
          ),
        );
      } else if (ev.kind === 'done' || ev.kind === 'cancelled' || ev.kind === 'error') {
        if (ev.kind === 'cancelled') cancelledRef.current = true;
        if (ev.kind === 'error') cancelledRef.current = false;
        setPendingApproval(null);
      }
    }).then((fn) => {
      if (disposed) fn();
      else unlisten = fn;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }, []);

  useEffect(() => {
    if (!streaming && !pendingApproval) return;
    const id = window.setInterval(() => setNowMs(Date.now()), 250);
    return () => window.clearInterval(id);
  }, [streaming, pendingApproval]);

  useEffect(() => {
    if (!allPanelOpen) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        if (renamingId) cancelRename();
        setAllPanelOpen(false);
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [allPanelOpen, renamingId, cancelRename]);

  useEffect(() => {
    const el = scrollerRef.current;
    if (!el) return;
    const hasConversation =
      (activeSession?.messages.length ?? 0) > 0 ||
      streaming ||
      streamStopped ||
      streamContent.length > 0 ||
      streamTools.length > 0;
    if (!hasConversation) {
      el.scrollTop = 0;
      return;
    }
    if (!stickToBottomRef.current) return;
    el.scrollTop = el.scrollHeight;
  }, [
    activeSession?.id,
    activeSession?.messages.length,
    streaming,
    streamStopped,
    streamContent,
    streamTools.length,
    pendingApproval,
  ]);

  const clearStream = useCallback(() => {
    setStreamContent('');
    setStreamTools([]);
    setPendingApproval(null);
    setRememberMutating(false);
    setStreamStopped(false);
    setRunStartedAt(null);
    autoRejectedRef.current = null;
  }, []);

  const handleApproval = useCallback(
    async (approved: boolean) => {
      if (!pendingApproval) return;
      const { approvalId, risk } = pendingApproval;
      const remember = approved && risk === 'mutating' && rememberMutating;
      setPendingApproval(null);
      setRememberMutating(false);
      try {
        await agentRespondApproval(approvalId, approved, remember);
      } catch (err) {
        onToast('提交审批失败', String(err), 'error');
      }
    },
    [pendingApproval, rememberMutating, onToast],
  );

  const approvalRemaining = pendingApproval
    ? Math.max(0, Math.ceil((pendingApproval.receivedAtMs + APPROVAL_TIMEOUT_MS - nowMs) / 1000))
    : 0;

  useEffect(() => {
    if (!pendingApproval) {
      autoRejectedRef.current = null;
      return;
    }
    if (nowMs < pendingApproval.receivedAtMs + APPROVAL_TIMEOUT_MS) return;
    if (autoRejectedRef.current === pendingApproval.approvalId) return;
    autoRejectedRef.current = pendingApproval.approvalId;
    void handleApproval(false);
  }, [nowMs, pendingApproval, handleApproval]);

  const handleReasoningEffortChange = useCallback(
    (next: AgentReasoningEffort) => {
      setReasoningEffort(next);
      const sessionId = activeSession?.id;
      if (!sessionId) return;
      setActiveSession((cur) =>
        cur && cur.id === sessionId ? { ...cur, reasoningEffort: next } : cur,
      );
      void agentSetReasoningEffort(sessionId, next).catch((err) => {
        onToast('保存思考强度失败', String(err), 'error');
      });
    },
    [activeSession?.id, onToast],
  );

  const handleNewSession = () => {
    if (streaming) return;
    if (renamingId) cancelRename();
    clearStream();
    setActiveSession(null);
    setInputText('');
    setConfirmDeleteId(null);
    setAllConfirmDeleteId(null);
    setAllPanelOpen(false);
    setSessionQuery('');
    stickToBottomRef.current = true;
    window.requestAnimationFrame(() => textareaRef.current?.focus());
  };

  const handleSelectSession = async (id: string) => {
    if (streaming) return;
    if (renamingId) void commitRename();
    setConfirmDeleteId(null);
    setAllConfirmDeleteId(null);
    setAllPanelOpen(false);
    setSessionQuery('');
    clearStream();
    try {
      const loaded = await agentGetSession(id);
      setActiveSession(loaded);
      stickToBottomRef.current = true;
    } catch (err) {
      onToast('读取会话失败', String(err), 'error');
    }
  };

  const handleDeleteSession = async (id: string) => {
    if (streaming) return;
    if (renamingId === id) cancelRename();
    setConfirmDeleteId(null);
    setAllConfirmDeleteId(null);
    try {
      await agentDeleteSession(id);
      const list = await refreshSessions();
      if (activeSession?.id === id) {
        clearStream();
        if (list.length > 0) {
          try {
            setActiveSession(await agentGetSession(list[0].id));
          } catch {
            setActiveSession(null);
          }
        } else {
          setActiveSession(null);
        }
        stickToBottomRef.current = true;
      }
    } catch (err) {
      onToast('删除会话失败', String(err), 'error');
    }
  };

  const handleSend = async () => {
    const text = inputText.trim();
    if (!text || streaming) return;
    if (!hasUsableModel) {
      onToast('未配置可用模型', '请先在 Agent 设置中填写 API Key，或启动本地 Ollama。', 'warn');
      return;
    }

    let session = activeSession;
    if (!session) {
      try {
        session = await agentCreateSession('新会话', reasoningEffort);
        setActiveSession(session);
      } catch (err) {
        onToast('创建会话失败', String(err), 'error');
        return;
      }
    }
    const sessionId = session.id;

    const optimisticUser: AgentStoredMessage = {
      id: `local_${Date.now()}`,
      role: 'user',
      content: text,
      reasoning: '',
      toolTraces: [],
      createdAtMs: Date.now(),
    };
    setActiveSession({
      ...session,
      messages: [...session.messages, optimisticUser],
    });
    setInputText('');
    if (textareaRef.current) textareaRef.current.style.height = 'auto';

    const runId = `run_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 7)}`;
    const startedAt = Date.now();
    activeRunIdRef.current = runId;
    runSessionIdRef.current = sessionId;
    cancelledRef.current = false;
    autoRejectedRef.current = null;
    setActiveRunId(runId);
    setRunStartedAt(startedAt);
    setNowMs(startedAt);
    setStreaming(true);
    setStreamStopped(false);
    setStreamContent('');
    setStreamTools([]);
    setPendingApproval(null);
    setRememberMutating(false);
    stickToBottomRef.current = true;

    let wasCancelled = false;
    let reloaded = false;
    try {
      await agentSendMessage({
        sessionId,
        runId,
        message: text,
        providerId: effectiveProvider?.id ?? null,
        reasoningEffort,
      });
      const updated = await agentGetSession(sessionId).catch(() => null);
      if (updated) {
        reloaded = true;
        setActiveSession((cur) => (cur && cur.id === sessionId ? updated : cur));
      }
    } catch (err) {
      const msg = String(err);
      wasCancelled = cancelledRef.current || msg.includes('已取消');
      if (wasCancelled) {
        setStreamStopped(true);
      } else {
        onToast('运行失败', msg, 'error');
        const updated = await agentGetSession(sessionId).catch(() => null);
        if (updated) {
          reloaded = true;
          setActiveSession((cur) => (cur && cur.id === sessionId ? updated : cur));
        }
      }
    } finally {
      setStreaming(false);
      setActiveRunId(null);
      activeRunIdRef.current = null;
      runSessionIdRef.current = null;
      setPendingApproval(null);
      setRememberMutating(false);
      const keepLive = wasCancelled || !reloaded;
      if (keepLive) {
        if (!wasCancelled) setStreamStopped(true);
      } else {
        setStreamContent('');
        setStreamTools([]);
        setRunStartedAt(null);
        setStreamStopped(false);
      }
      await refreshSessions();
    }
  };

  const handleCancel = () => {
    if (activeRunId) {
      void agentCancelRun(activeRunId);
    }
  };

  const handleScrollerScroll = () => {
    const el = scrollerRef.current;
    if (!el) return;
    stickToBottomRef.current = el.scrollHeight - el.scrollTop - el.clientHeight < 80;
  };

  const chatMessages = useMemo(
    () =>
      (activeSession?.messages ?? []).filter(
        (m) =>
          m.role === 'user' ||
          (m.role === 'assistant' && (m.content.trim().length > 0 || m.toolTraces.length > 0)),
      ),
    [activeSession],
  );

  const lastAssistant = useMemo(() => {
    for (let i = chatMessages.length - 1; i >= 0; i--) {
      if (chatMessages[i].role === 'assistant') return chatMessages[i];
    }
    return null;
  }, [chatMessages]);

  const activeId = activeSession?.id ?? null;
  const visibleSessions = useMemo(() => {
    const top = sessions.slice(0, 5);
    if (!activeId || top.some((s) => s.id === activeId)) return top;
    const active = sessions.find((s) => s.id === activeId);
    if (!active) return top;
    return [active, ...sessions.filter((s) => s.id !== activeId).slice(0, 4)];
  }, [sessions, activeId]);

  const filteredSessions = useMemo(() => {
    const query = sessionQuery.trim().toLowerCase();
    if (!query) return sessions;
    return sessions.filter((s) => (s.title || '新会话').toLowerCase().includes(query));
  }, [sessions, sessionQuery]);

  const sessionOrdinal = useCallback(
    (id: string) => {
      const position = sessions.findIndex((s) => s.id === id);
      return pad2(Math.max(1, sessions.length - (position < 0 ? sessions.length - 1 : position)));
    },
    [sessions],
  );

  const liveVisible =
    streaming ||
    streamStopped ||
    streamContent.length > 0 ||
    streamTools.length > 0;
  const showEmpty = chatMessages.length === 0 && !liveVisible;
  const elapsedSecs =
    streaming && runStartedAt ? Math.max(0, Math.floor((nowMs - runStartedAt) / 1000)) : 0;
  const canSend = inputText.trim().length > 0 && hasUsableModel && !streaming;

  const enabledRuleCount = automations ? automations.filter((r) => r.enabled).length : 0;
  const nextDuty = automations ? nextAutomation(automations) : null;

  const pickQuickPrompt = (prompt: string) => {
    setInputText(prompt);
    window.requestAnimationFrame(() => {
      const el = textareaRef.current;
      if (!el) return;
      el.focus();
      el.style.height = 'auto';
      el.style.height = `${Math.min(el.scrollHeight, 120)}px`;
      el.setSelectionRange(prompt.length, prompt.length);
    });
  };

  const renderStoredMessage = (m: AgentStoredMessage) => {
    const time = formatClock(m.createdAtMs);
    if (m.role === 'user') {
      return (
        <div key={m.id} className="agent-msg agent-msg-user">
          <div className="agent-msg-bubble" title={time}>
            {m.content}
          </div>
        </div>
      );
    }
    return (
      <div key={m.id} className="agent-msg agent-msg-assistant">
        {m.toolTraces.length > 0 ? (
          <div className="agent-tool-list">
            {m.toolTraces.map((tr) => (
              <ToolTraceRow key={tr.id} trace={tr} />
            ))}
          </div>
        ) : null}
        {m.content ? (
          <div className="agent-answer-body">
            <MarkdownText text={m.content} onOpenExternalUrl={onOpenExternalUrl} />
          </div>
        ) : null}
        {m.content ? (
          <div className="agent-answer-foot">
            <CopyButton text={m.content} />
            <span className="agent-answer-time">{time}</span>
          </div>
        ) : null}
      </div>
    );
  };

  const renderRenameInput = () => (
    <span className="agent-rename-box">
      <input
        ref={renameInputRef}
        className="agent-rename-input"
        value={renameDraft}
        maxLength={64}
        disabled={renameSaving}
        aria-label="重命名会话"
        onChange={(e) => setRenameDraft(e.target.value)}
        onKeyDown={(e) => {
          e.stopPropagation();
          if (e.key === 'Enter') {
            e.preventDefault();
            void commitRename();
          } else if (e.key === 'Escape') {
            e.preventDefault();
            cancelRename();
          }
        }}
        onBlur={() => {
          void commitRename();
        }}
        onClick={(e) => e.stopPropagation()}
        onDoubleClick={(e) => e.stopPropagation()}
      />
      <button
        type="button"
        className="agent-rename-ok"
        aria-label="保存标题"
        disabled={renameSaving}
        onMouseDown={(e) => e.preventDefault()}
        onClick={(e) => {
          e.stopPropagation();
          void commitRename();
        }}
      >
        <Check size={12} />
      </button>
      <button
        type="button"
        className="agent-rename-cancel"
        aria-label="取消重命名"
        disabled={renameSaving}
        onMouseDown={(e) => e.preventDefault()}
        onClick={(e) => {
          e.stopPropagation();
          cancelRename();
        }}
      >
        <X size={12} />
      </button>
    </span>
  );

  return (
    <section className="curtain-page agent-page" aria-label="Agent">
      <div className="page-header">
        <div className="page-title-group">
          <h1 className="page-title">{t('agent.title')}</h1>
          <span className="page-count">{activeSession?.title || t('agent.newChat')}</span>
        </div>
        <div className="page-head-actions">
          <button
            type="button"
            className="btn-secondary"
            onClick={() => onOpenSettings('automations')}
          >
            <RefreshCw size={13} />
            <span>{t('agent.settings')}</span>
          </button>
          <button
            type="button"
            className="btn-secondary"
            onClick={() => onOpenSettings('providers')}
          >
            <SlidersHorizontal size={13} />
            <span>{t('nav.settings')}</span>
          </button>
        </div>
      </div>

      <div className="agent-ticket-strip">
        <button
          type="button"
          className="agent-strip-new"
          disabled={streaming}
          onClick={handleNewSession}
        >
          <Plus size={12} />
          <span>{t('agent.newChat')}</span>
        </button>
        <div className="agent-ticket-tabs" role="tablist" aria-label="最近会话">
          {visibleSessions.map((s) => {
            const active = activeSession?.id === s.id;
            const confirming = confirmDeleteId === s.id;
            const editing = renamingId === s.id && !allPanelOpen;
            return (
              <div
                key={s.id}
                className={`agent-ticket-tab${active ? ' active' : ''}${editing ? ' editing' : ''}`}
                role="presentation"
              >
                {editing ? (
                  <>
                    <span className="t-idx">{sessionOrdinal(s.id)}</span>
                    {renderRenameInput()}
                  </>
                ) : (
                  <>
                    <button
                      type="button"
                      role="tab"
                      aria-selected={active}
                      className="agent-ticket-tab-main"
                      disabled={streaming}
                      title={`${s.title || '新会话'}（双击重命名）`}
                      onClick={() => void handleSelectSession(s.id)}
                      onDoubleClick={(e) => {
                        e.preventDefault();
                        e.stopPropagation();
                        startRename(s);
                      }}
                    >
                      <span className="t-idx">{sessionOrdinal(s.id)}</span>
                      <span className="t-title">{s.title || '新会话'}</span>
                    </button>
                    {active ? (
                      confirming ? (
                        <span className="agent-ticket-confirm">
                          <button
                            type="button"
                            className="danger"
                            onClick={() => void handleDeleteSession(s.id)}
                          >
                            删除
                          </button>
                          <button type="button" onClick={() => setConfirmDeleteId(null)}>
                            取消
                          </button>
                        </span>
                      ) : (
                        <span className="agent-ticket-actions">
                          <button
                            type="button"
                            className="t-edit"
                            title="重命名会话"
                            aria-label={`重命名会话 ${s.title || '新会话'}`}
                            disabled={streaming}
                            onClick={() => startRename(s)}
                          >
                            <Pencil size={11} />
                          </button>
                          <button
                            type="button"
                            className="t-x"
                            aria-label={`删除会话 ${s.title}`}
                            disabled={streaming}
                            onClick={() => setConfirmDeleteId(s.id)}
                          >
                            <X size={11} />
                          </button>
                        </span>
                      )
                    ) : null}
                  </>
                )}
              </div>
            );
          })}
        </div>
        <button
          type="button"
          className="agent-strip-more"
          aria-expanded={allPanelOpen}
          onClick={() => {
            if (allPanelOpen && renamingId) cancelRename();
            setAllPanelOpen((v) => !v);
            setAllConfirmDeleteId(null);
          }}
        >
          <span>全部 {sessions.length}</span>
          <ChevronDown size={12} />
        </button>

        {allPanelOpen ? (
          <>
            <div
              className="agent-all-scrim"
              aria-hidden="true"
              onClick={() => {
                if (renamingId) cancelRename();
                setAllPanelOpen(false);
              }}
            />
            <div className="agent-all-panel" role="dialog" aria-label="全部会话">
              <div className="agent-all-head">
                <span className="label-mono">
                  <span className="tick" />
                  全部会话 · {filteredSessions.length}
                </span>
                <label className="agent-all-search">
                  <Search size={12} />
                  <input
                    type="search"
                    value={sessionQuery}
                    placeholder="搜索会话标题"
                    aria-label="搜索会话标题"
                    onChange={(e) => setSessionQuery(e.target.value)}
                  />
                </label>
              </div>
              <div className="agent-all-list scroller">
                {filteredSessions.length === 0 ? (
                  <div className="agent-all-empty">
                    {sessions.length === 0 ? '还没有会话' : '没有匹配的会话'}
                  </div>
                ) : (
                  filteredSessions.map((s) => {
                    const active = activeSession?.id === s.id;
                    const confirming = allConfirmDeleteId === s.id;
                    const editing = renamingId === s.id && allPanelOpen;
                    return (
                      <div
                        key={s.id}
                        className={`agent-all-row${active ? ' active' : ''}${editing ? ' editing' : ''}`}
                      >
                        {editing ? (
                          <div className="agent-all-rename">
                            <span className="a-idx">{sessionOrdinal(s.id)}</span>
                            {renderRenameInput()}
                          </div>
                        ) : (
                          <>
                            <button
                              type="button"
                              className="agent-all-main"
                              disabled={streaming}
                              onClick={() => void handleSelectSession(s.id)}
                            >
                              <span className="a-idx">{sessionOrdinal(s.id)}</span>
                              <span className="a-main">
                                <span className="a-title">{s.title || '新会话'}</span>
                                <span className="a-sub">
                                  {s.messageCount} 条消息 · {formatSessionTime(s.updatedAtMs)}
                                </span>
                              </span>
                            </button>
                            {confirming ? (
                              <span className="agent-all-confirm">
                                <button
                                  type="button"
                                  className="danger"
                                  onClick={() => void handleDeleteSession(s.id)}
                                >
                                  删除
                                </button>
                                <button type="button" onClick={() => setAllConfirmDeleteId(null)}>
                                  取消
                                </button>
                              </span>
                            ) : (
                              <>
                                <button
                                  type="button"
                                  className="agent-all-edit"
                                  title="重命名会话"
                                  aria-label={`重命名会话 ${s.title || '新会话'}`}
                                  disabled={streaming}
                                  onClick={() => startRename(s)}
                                >
                                  <Pencil size={12} />
                                </button>
                                <button
                                  type="button"
                                  className="agent-all-del"
                                  aria-label={`删除会话 ${s.title}`}
                                  disabled={streaming}
                                  onClick={() => setAllConfirmDeleteId(s.id)}
                                >
                                  <Trash2 size={12} />
                                </button>
                              </>
                            )}
                          </>
                        )}
                      </div>
                    );
                  })
                )}
              </div>
              <div className="agent-all-foot">会话历史保存在本机</div>
            </div>
          </>
        ) : null}
      </div>

      <div className="agent-ticket-grid">
        <div
          ref={scrollerRef}
          className="agent-ticket-main scroller"
          onScroll={handleScrollerScroll}
        >
          {showEmpty ? (
            hasUsableModel ? (
              <div className="agent-empty-wrap">
                <h2 className="agent-empty-title">新会话</h2>
                <p className="agent-empty-contract">
                  调用本机工具查询状态、日志、树脂与祈愿，修改 Mod
                  配置或自动化规则；写入和启动游戏前会先询问你。
                </p>
                <div className="agent-quick-head">
                  <span className="label-mono">
                    <span className="tick" />
                    快捷工序
                  </span>
                </div>
                <div className="agent-quick-list">
                  {STARTER_PROMPTS.map((sp) => (
                    <button
                      key={sp.domain}
                      type="button"
                      className="agent-quick-row"
                      onClick={() => pickQuickPrompt(sp.prompt)}
                    >
                      <span className="q-domain">{sp.domain}</span>
                      <span className="q-text">{sp.label}</span>
                      <span className="q-hint">{sp.hint ? `${sp.hint} · ↵` : '↵'}</span>
                    </button>
                  ))}
                </div>
                <div className="agent-quick-note">点击一行填入输入框，不会直接发送。</div>
              </div>
            ) : (
              <div className="agent-empty-wrap">
                <h2 className="agent-empty-title">还没有可用的模型</h2>
                <p className="agent-empty-contract">
                  配置一个模型后才能开始；API Key 只保存在本机。
                </p>
                <div className="agent-guide-actions">
                  <button
                    type="button"
                    className="btn-primary"
                    onClick={() => onOpenSettings('providers')}
                  >
                    <SlidersHorizontal size={12} />
                    <span>配置模型</span>
                  </button>
                </div>
                <div className="agent-guide-providers">
                  {providers.length === 0 ? (
                    <div className="agent-gp-row">
                      <span className="agent-gp-name">尚未添加模型</span>
                      <span className="agent-gp-state">前往 Agent 设置</span>
                    </div>
                  ) : (
                    providers.map((p) => {
                      const state = !p.enabled
                        ? '已停用'
                        : p.kind === 'ollama'
                          ? '需要本地服务运行'
                          : p.hasApiKey
                            ? '可用'
                            : '未配置 API Key';
                      return (
                        <div
                          key={p.id}
                          className={`agent-gp-row${isProviderUsable(p) ? ' is-ok' : ''}`}
                        >
                          <span className="agent-gp-name">{p.name}</span>
                          <span className="agent-gp-state">{state}</span>
                        </div>
                      );
                    })
                  )}
                </div>
              </div>
            )
          ) : (
            <div className="agent-chat-flow">
              {chatMessages.map((m) => renderStoredMessage(m))}
              {liveVisible ? (
                <div className="agent-msg agent-msg-assistant agent-live-turn">
                  <div className={`agent-run-status${streamStopped ? ' stopped' : ''}`}>
                    <span className="agent-run-dot" aria-hidden="true" />
                    {streamStopped
                      ? streamContent || streamTools.length > 0
                        ? '已停止 · 已保留生成内容'
                        : '已停止'
                      : `运行中 · ${formatElapsed(elapsedSecs)}`}
                  </div>
                  {streamTools.length > 0 ? (
                    <div className="agent-tool-list">
                      {streamTools.map((tr) => (
                        <ToolTraceRow
                          key={tr.id}
                          trace={tr}
                          waiting={pendingApproval?.toolCallId === tr.id}
                          stopped={streamStopped}
                        />
                      ))}
                    </div>
                  ) : null}
                  {pendingApproval ? (
                    <ApprovalSignoff
                      approval={pendingApproval}
                      remainingSecs={approvalRemaining}
                      remember={rememberMutating}
                      onRememberChange={setRememberMutating}
                      onApprove={() => void handleApproval(true)}
                      onReject={() => void handleApproval(false)}
                      containerRef={approvalRef}
                    />
                  ) : null}
                  {streamContent ? (
                    <div className="agent-answer-body">
                      <MarkdownText text={streamContent} onOpenExternalUrl={onOpenExternalUrl} />
                      {!streamStopped ? <span className="stream-caret" aria-hidden="true" /> : null}
                    </div>
                  ) : null}
                  {!streamContent &&
                  !streamStopped &&
                  !pendingApproval &&
                  streamTools.length === 0 ? (
                    <div className="agent-typing">等待模型响应…</div>
                  ) : null}
                  {streamStopped && streamContent ? (
                    <div className="agent-answer-foot">
                      <CopyButton text={streamContent} />
                      <span className="agent-answer-time">
                        {formatClock(runStartedAt ?? activeSession?.updatedAtMs ?? Date.now())}
                      </span>
                    </div>
                  ) : null}
                </div>
              ) : null}
            </div>
          )}
        </div>

        <aside className="agent-ticket-margin" aria-label="运行信息">
          <div className="mg-block">
            <span className="mg-k">模型</span>
            <span className={`mg-v${effectiveProvider ? ' mono' : ''}`}>{modelLabel}</span>
          </div>
          <div className="mg-block">
            <span className="mg-k">思考强度</span>
            <span className="mg-v">{reasoningEffortLabel(reasoningEffort)}</span>
          </div>
          {streaming ? (
            <>
              <div className="mg-block">
                <span className="mg-k">步数</span>
                <span className="mg-v mono">
                  {streamTools.length} / {config?.maxToolSteps ?? 8}
                </span>
              </div>
              <div className="mg-block">
                <span className="mg-k">用时</span>
                <span className="mg-v mono">{formatElapsed(elapsedSecs)}</span>
              </div>
              {pendingApproval ? (
                <>
                  <div className="mg-rule" />
                  <div
                    className={`mg-pending${pendingApproval.risk === 'action' ? ' action' : ''}`}
                  >
                    <span className="k">待签 1</span>
                    <span className="v">
                      {pendingApproval.risk === 'action' ? '启动游戏' : '写入配置'}
                    </span>
                    <button
                      type="button"
                      className="mg-link"
                      onClick={() =>
                        approvalRef.current?.scrollIntoView({ behavior: 'smooth', block: 'center' })
                      }
                    >
                      定位 →
                    </button>
                  </div>
                </>
              ) : null}
            </>
          ) : streamStopped ? (
            <>
              <div className="mg-block">
                <span className="mg-k">步数</span>
                <span className="mg-v mono">
                  {streamTools.length} / {config?.maxToolSteps ?? 8}
                </span>
              </div>
              <div className="mg-block">
                <span className="mg-k">保留</span>
                <span className="mg-v">已生成内容</span>
              </div>
            </>
          ) : (
            <>
              <div className="mg-block">
                <span className="mg-k">审批策略</span>
                <span className="mg-v">{approvalPolicyText}</span>
              </div>
              {lastAssistant ? (
                <div className="mg-block">
                  <span className="mg-k">本轮</span>
                  <span className="mg-v">已完成 · {lastAssistant.toolTraces.length} 步</span>
                </div>
              ) : null}
            </>
          )}
          {automations !== null ? (
            <>
              <div className="mg-rule" />
              <div className="mg-block">
                <span className="mg-k">值守</span>
                <span className="mg-v">
                  {nextDuty ? `下一班 ${nextDuty.time} · ${nextDuty.name}` : '未启用定时规则'}
                </span>
              </div>
              <div className="mg-block">
                <span className="mg-k">启用规则</span>
                <span className="mg-v">
                  {enabledRuleCount} / {automations.length}
                </span>
              </div>
              <button
                type="button"
                className="mg-link"
                onClick={() => onOpenSettings('automations')}
              >
                规则 →
              </button>
            </>
          ) : null}
          <div className="mg-foot">
            SPINDLE
            <br />
            LOAD BEFORE MAIN
          </div>
        </aside>
      </div>

      <form
        className="agent-ticket-composer"
        onSubmit={(e) => {
          e.preventDefault();
          void handleSend();
        }}
      >
        <div className="agent-comp-main">
          <textarea
            ref={textareaRef}
            rows={1}
            placeholder={t('agent.inputPlaceholder')}
            aria-label={t('agent.inputPlaceholder')}
            value={inputText}
            onChange={(e) => {
              setInputText(e.target.value);
              const el = e.currentTarget;
              el.style.height = 'auto';
              el.style.height = `${Math.min(el.scrollHeight, 120)}px`;
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) {
                e.preventDefault();
                void handleSend();
              }
            }}
          />
          <div className="agent-comp-row">
            <span className="agent-comp-policy">{approvalPolicyText}</span>
            <div className="agent-comp-right">
              {hasUsableModel ? (
                <ModelEffortControl
                  effort={reasoningEffort}
                  onEffortChange={handleReasoningEffortChange}
                  providerId={effectiveProvider?.id ?? ''}
                  options={modelOptions}
                  onProviderChange={setSelectedProviderId}
                  disabled={streaming}
                />
              ) : (
                <button
                  type="button"
                  className="agent-model-select missing"
                  onClick={() => onOpenSettings('providers')}
                >
                  <span className="dot" />
                  <span className="m-name">{t('agent.effortUnconfigured')}</span>
                </button>
              )}
              {streaming ? (
                <button type="button" className="btn-primary is-stop" onClick={handleCancel}>
                  <Square size={11} />
                  <span>{t('agent.stop')}</span>
                </button>
              ) : (
                <button
                  type="submit"
                  className={`btn-primary${canSend ? '' : ' is-disabled'}`}
                  disabled={!canSend}
                >
                  <Send size={12} />
                  <span>{t('agent.send')}</span>
                </button>
              )}
            </div>
          </div>
        </div>
      </form>
    </section>
  );
}
