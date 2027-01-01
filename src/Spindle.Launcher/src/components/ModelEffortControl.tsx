// @refresh reset
import {
  useCallback,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
} from 'react';
import { createPortal } from 'react-dom';
import { Check, ChevronDown, ChevronLeft, ChevronRight, RotateCcw } from 'lucide-react';
import type { AgentReasoningEffort } from '../types';

export const REASONING_EFFORT_LEVELS: AgentReasoningEffort[] = [
  'low',
  'medium',
  'high',
  'xhigh',
];

const REASONING_EFFORT_LABELS: Record<AgentReasoningEffort, string> = {
  low: '低',
  medium: '中',
  high: '高',
  xhigh: '极高',
};

export function reasoningEffortLabel(value: AgentReasoningEffort): string {
  return REASONING_EFFORT_LABELS[value] ?? REASONING_EFFORT_LABELS.medium;
}

export interface ModelEffortOption {
  value: string;
  label: string;
  detail?: string;
  badge?: string;
  badgeTone?: 'warn' | 'muted';
  dot?: 'ok' | 'warn' | 'off';
  disabled?: boolean;
}

interface ModelEffortControlProps {
  effort: AgentReasoningEffort;
  onEffortChange: (value: AgentReasoningEffort) => void;
  providerId: string;
  options: ModelEffortOption[];
  onProviderChange: (value: string) => void;
  disabled?: boolean;
}

interface MenuPosition {
  left: number;
  top: number;
  width: number;
  mode: 'top' | 'bottom';
}

type PanelView = 'effort' | 'models';
type FocusTarget = 'range' | 'model';

const MENU_WIDTH = 240;
const MENU_EDGE = 8;
const MENU_GAP = 8;

function clampIndex(index: number): number {
  return Math.max(0, Math.min(REASONING_EFFORT_LEVELS.length - 1, index));
}

export function ModelEffortControl({
  effort,
  onEffortChange,
  providerId,
  options,
  onProviderChange,
  disabled = false,
}: ModelEffortControlProps) {
  const [open, setOpen] = useState(false);
  const [view, setView] = useState<PanelView>('effort');
  const [position, setPosition] = useState<MenuPosition | null>(null);
  const baseId = useId().replace(/:/g, '');
  const menuId = `agent-model-effort-menu-${baseId}`;
  const triggerRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const rangeRef = useRef<HTMLInputElement>(null);
  const modelRowRef = useRef<HTMLButtonElement>(null);
  const focusTargetRef = useRef<FocusTarget>('range');

  const index = Math.max(0, REASONING_EFFORT_LEVELS.indexOf(effort));
  const ratio = index / (REASONING_EFFORT_LEVELS.length - 1);
  const effortLabel = reasoningEffortLabel(effort);
  const selectedModel = options.find((option) => option.value === providerId) ?? null;
  const modelName = selectedModel?.detail || selectedModel?.label || '未配置模型';
  const modelLine = selectedModel
    ? selectedModel.detail
      ? `${selectedModel.label} · ${selectedModel.detail}`
      : selectedModel.label
    : '未配置模型';

  const close = useCallback((refocus = false) => {
    setOpen(false);
    setView('effort');
    setPosition(null);
    if (refocus) {
      requestAnimationFrame(() => triggerRef.current?.focus());
    }
  }, []);

  const commit = useCallback(
    (nextIndex: number) => {
      if (disabled) return;
      const next = REASONING_EFFORT_LEVELS[clampIndex(nextIndex)];
      if (next && next !== effort) onEffortChange(next);
    },
    [disabled, effort, onEffortChange],
  );

  useEffect(() => {
    if (disabled && open) close(false);
  }, [disabled, open, close]);

  useEffect(() => {
    if (!open) return;
    const handlePointerDown = (event: PointerEvent) => {
      const target = event.target as Node;
      if (triggerRef.current?.contains(target) || menuRef.current?.contains(target)) return;
      close(false);
    };
    document.addEventListener('pointerdown', handlePointerDown, true);
    return () => document.removeEventListener('pointerdown', handlePointerDown, true);
  }, [open, close]);

  useEffect(() => {
    if (!open) return;
    const frame = requestAnimationFrame(() => {
      if (view === 'models') {
        const menu = menuRef.current;
        const selected = menu?.querySelector<HTMLButtonElement>(
          '.agent-um-opt.is-selected:not(:disabled)',
        );
        const first = menu?.querySelector<HTMLButtonElement>('.agent-um-opt:not(:disabled)');
        (selected ?? first)?.focus();
        return;
      }
      if (focusTargetRef.current === 'model') {
        modelRowRef.current?.focus();
      } else {
        rangeRef.current?.focus();
      }
    });
    return () => cancelAnimationFrame(frame);
  }, [open, view]);

  useLayoutEffect(() => {
    if (!open) return;
    const update = () => {
      const trigger = triggerRef.current;
      if (!trigger) return;
      const rect = trigger.getBoundingClientRect();
      const viewportW = window.innerWidth;
      const viewportH = window.innerHeight;
      const width = Math.min(MENU_WIDTH, viewportW - MENU_EDGE * 2);
      let left = rect.left + rect.width / 2 - width / 2;
      left = Math.max(MENU_EDGE, Math.min(left, viewportW - width - MENU_EDGE));
      const above = rect.top - MENU_GAP - MENU_EDGE;
      const below = viewportH - rect.bottom - MENU_GAP - MENU_EDGE;
      const fallbackHeight = view === 'models' ? 44 + options.length * 33 : 86;
      const height = Math.min(menuRef.current?.offsetHeight ?? fallbackHeight, viewportH - MENU_EDGE * 2);
      const mode: 'top' | 'bottom' = above >= height || above >= below ? 'top' : 'bottom';
      const top =
        mode === 'top'
          ? Math.max(MENU_EDGE, rect.top - MENU_GAP - height)
          : Math.min(viewportH - MENU_EDGE - height, rect.bottom + MENU_GAP);
      const next: MenuPosition = { left, top, width, mode };
      setPosition((prev) => (prev && JSON.stringify(prev) === JSON.stringify(next) ? prev : next));
    };
    update();
    window.addEventListener('resize', update);
    window.addEventListener('scroll', update, true);
    return () => {
      window.removeEventListener('resize', update);
      window.removeEventListener('scroll', update, true);
    };
  }, [open, view, options.length, position]);

  const handleTriggerKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (event.key === 'Escape' && open) {
      event.preventDefault();
      close(true);
    }
  };

  const moveModelFocus = (direction: 1 | -1) => {
    const items = Array.from(
      menuRef.current?.querySelectorAll<HTMLButtonElement>('.agent-um-opt:not(:disabled)') ?? [],
    );
    if (items.length === 0) return false;
    const current = document.activeElement as HTMLButtonElement | null;
    const currentIndex = current ? items.indexOf(current) : -1;
    if (currentIndex === -1) return false;
    const next = (currentIndex + direction + items.length) % items.length;
    items[next]?.focus();
    return true;
  };

  const handleMenuKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    if (event.key === 'Escape') {
      event.preventDefault();
      event.stopPropagation();
      if (view === 'models') {
        focusTargetRef.current = 'model';
        setView('effort');
      } else {
        close(true);
      }
      return;
    }
    if (event.key === 'Tab') {
      const menu = menuRef.current;
      if (!menu) return;
      const focusable = Array.from(
        menu.querySelectorAll<HTMLElement>('button:not(:disabled), input:not(:disabled)'),
      );
      if (focusable.length === 0) return;
      const first = focusable[0];
      const last = focusable[focusable.length - 1];
      const active = document.activeElement;
      if (event.shiftKey) {
        if (active === first || !menu.contains(active)) {
          event.preventDefault();
          last.focus();
        }
      } else if (active === last) {
        event.preventDefault();
        first.focus();
      }
      return;
    }
    if (view === 'models' && (event.key === 'ArrowDown' || event.key === 'ArrowUp')) {
      const handled = moveModelFocus(event.key === 'ArrowDown' ? 1 : -1);
      if (handled) event.preventDefault();
    }
  };

  const handleSelectModel = (option: ModelEffortOption) => {
    if (option.disabled) return;
    onProviderChange(option.value);
    focusTargetRef.current = 'model';
    setView('effort');
  };

  const menuStyle: CSSProperties | null = position
    ? { left: position.left, top: position.top, width: position.width }
    : null;

  const rangeStyle = { '--slider-progress': `${ratio * 100}%` } as CSSProperties;
  const portalHost = triggerRef.current?.closest('dialog[open]') ?? document.body;

  return (
    <div className="agent-um">
      <button
        ref={triggerRef}
        type="button"
        className={`agent-um-trigger${open ? ' is-open' : ''}`}
        disabled={disabled}
        aria-label={`模型 ${modelName}，思考强度 ${effortLabel}`}
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-controls={open ? menuId : undefined}
        title="切换模型与思考强度"
        onClick={() => {
          if (disabled) return;
          if (open) {
            close(false);
          } else {
            focusTargetRef.current = 'range';
            setView('effort');
            setOpen(true);
          }
        }}
        onKeyDown={handleTriggerKeyDown}
      >
        <span className="agent-um-trigger-model">{modelName}</span>
        <span className="agent-um-trigger-sep" aria-hidden="true">
          ·
        </span>
        <span className="agent-um-trigger-tier">{effortLabel}</span>
        <ChevronDown className="agent-um-trigger-chev" size={11} aria-hidden="true" />
      </button>
      {open && position && menuStyle
        ? createPortal(
            <div
              ref={menuRef}
              id={menuId}
              role="dialog"
              aria-label="模型与思考强度"
              className={`agent-um-menu is-${position.mode}`}
              style={menuStyle}
              onKeyDown={handleMenuKeyDown}
            >
              {view === 'effort' ? (
                <>
                  <div className="agent-um-head">
                    <span className="agent-um-title">{effortLabel}</span>
                    {effort !== 'medium' ? (
                      <button
                        type="button"
                        className="agent-um-reset"
                        title="重置思考强度为 中"
                        aria-label="重置思考强度为 中"
                        onClick={() => {
                          commit(1);
                          rangeRef.current?.focus();
                        }}
                      >
                        <RotateCcw size={12} aria-hidden="true" />
                      </button>
                    ) : null}
                  </div>
                  <button
                    ref={modelRowRef}
                    type="button"
                    className="agent-um-model"
                    title="切换模型"
                    onClick={() => {
                      focusTargetRef.current = 'range';
                      setView('models');
                    }}
                  >
                    <span className="agent-um-model-text">{modelLine}</span>
                    <ChevronRight className="agent-um-model-chev" size={12} aria-hidden="true" />
                  </button>
                  <div className="agent-um-slider">
                    <input
                      ref={rangeRef}
                      type="range"
                      className="spindle-slider agent-um-range"
                      min={0}
                      max={REASONING_EFFORT_LEVELS.length - 1}
                      step={1}
                      value={index}
                      style={rangeStyle}
                      aria-label="思考强度"
                      aria-valuetext={`${effortLabel}，第 ${index + 1} 档，共 4 档`}
                      onChange={(event) => commit(Number(event.target.value))}
                    />
                  </div>
                  <div className="agent-um-levels" aria-hidden="true">
                    {REASONING_EFFORT_LEVELS.map((level, levelIndex) => (
                      <span
                        key={level}
                        className={`agent-um-level${level === effort ? ' is-active' : ''}`}
                        style={{
                          left: `${(levelIndex / (REASONING_EFFORT_LEVELS.length - 1)) * 100}%`,
                        }}
                      >
                        {REASONING_EFFORT_LABELS[level]}
                      </span>
                    ))}
                  </div>
                </>
              ) : (
                <>
                  <div className="agent-um-mv-head">
                    <button
                      type="button"
                      className="agent-um-back"
                      title="返回思考强度"
                      aria-label="返回思考强度"
                      onClick={() => {
                        focusTargetRef.current = 'model';
                        setView('effort');
                      }}
                    >
                      <ChevronLeft size={12} aria-hidden="true" />
                      <span>模型</span>
                    </button>
                  </div>
                  <div className="agent-um-options" role="listbox" aria-label="选择模型">
                    {options.map((option) => {
                      const active = option.value === providerId;
                      return (
                        <button
                          key={option.value}
                          type="button"
                          role="option"
                          aria-selected={active}
                          disabled={option.disabled}
                          className={`agent-um-opt${active ? ' is-selected' : ''}`}
                          onClick={() => handleSelectModel(option)}
                        >
                          <span className="agent-um-opt-main">
                            <span className="agent-um-opt-label">{option.label}</span>
                            {option.detail ? (
                              <span className="agent-um-opt-detail">{option.detail}</span>
                            ) : null}
                          </span>
                          {option.badge ? (
                            <span className={`agent-um-opt-state is-${option.badgeTone ?? 'muted'}`}>
                              {option.badge}
                            </span>
                          ) : null}
                          {active ? (
                            <Check className="agent-um-opt-check" size={12} aria-hidden="true" />
                          ) : null}
                        </button>
                      );
                    })}
                  </div>
                </>
              )}
            </div>,
            portalHost,
          )
        : null}
    </div>
  );
}
