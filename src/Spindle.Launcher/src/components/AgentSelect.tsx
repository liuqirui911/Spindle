import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
} from 'react';
import { createPortal } from 'react-dom';
import { Check, ChevronDown } from 'lucide-react';
import { useI18n } from '../i18n';

export type AgentSelectDot = 'ok' | 'warn' | 'off';

export interface AgentSelectOption {
  value: string;
  label: string;
  detail?: string;
  badge?: string;
  badgeTone?: 'warn' | 'muted';
  dot?: AgentSelectDot;
  disabled?: boolean;
}

interface AgentSelectProps {
  value: string;
  options: AgentSelectOption[];
  onChange: (value: string) => void;
  ariaLabel: string;
  className?: string;
  menuTitle?: string;
  menuMeta?: string;
  showHint?: boolean;
  menuWidth?: number;
  align?: 'start' | 'end';
  placement?: 'top' | 'bottom' | 'auto';
  variant?: 'compact' | 'field';
  disabled?: boolean;
}

interface MenuPosition {
  left: number;
  width: number;
  top?: number;
  bottom?: number;
  maxHeight: number;
  mode: 'top' | 'bottom';
}

function estimateMenuHeight(
  options: AgentSelectOption[],
  hasHead: boolean,
  hasHint: boolean,
): number {
  const rows = options.reduce((sum, option) => sum + (option.detail ? 48 : 38), 0);
  return Math.min(360, 12 + (hasHead ? 34 : 0) + (hasHint ? 27 : 0) + rows);
}

export function AgentSelect({
  value,
  options,
  onChange,
  ariaLabel,
  className,
  menuTitle,
  menuMeta,
  showHint = false,
  menuWidth,
  align = 'end',
  placement = 'auto',
  variant = 'compact',
  disabled = false,
}: AgentSelectProps) {
  const { t } = useI18n();
  const [open, setOpen] = useState(false);
  const [activeIndex, setActiveIndex] = useState(-1);
  const [position, setPosition] = useState<MenuPosition | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  const triggerRef = useRef<HTMLButtonElement>(null);
  const menuRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const baseId = useId().replace(/:/g, '');
  const listId = `agent-select-${baseId}`;
  const optionId = (index: number) => `${listId}-opt-${index}`;

  const selected = options.find((option) => option.value === value) ?? null;
  const enabledIndexes = options
    .map((option, index) => (option.disabled ? -1 : index))
    .filter((index) => index >= 0);
  const triggerText = selected
    ? variant === 'compact' && selected.detail
      ? `${selected.label} · ${selected.detail}`
      : selected.label
    : t('agent.unselected');

  const close = (refocus = false) => {
    setOpen(false);
    setActiveIndex(-1);
    setPosition(null);
    if (refocus) {
      requestAnimationFrame(() => triggerRef.current?.focus());
    }
  };

  const openMenu = (direction: 1 | -1 = 1) => {
    if (disabled) return;
    const selectedEnabled = options.findIndex(
      (option) => option.value === value && !option.disabled,
    );
    const first = enabledIndexes[0] ?? -1;
    const last = enabledIndexes[enabledIndexes.length - 1] ?? -1;
    if (selectedEnabled >= 0) {
      setActiveIndex(selectedEnabled);
    } else {
      setActiveIndex(direction === 1 ? first : last);
    }
    setOpen(true);
  };

  const moveActive = (step: 1 | -1) => {
    if (enabledIndexes.length === 0) return;
    const current = enabledIndexes.indexOf(activeIndex);
    const next =
      current < 0
        ? step > 0
          ? 0
          : enabledIndexes.length - 1
        : (current + step + enabledIndexes.length) % enabledIndexes.length;
    setActiveIndex(enabledIndexes[next]);
  };

  const pick = (index: number) => {
    const option = options[index];
    if (!option || option.disabled) return;
    onChange(option.value);
    close(true);
  };

  useEffect(() => {
    if (!open) return;
    const handlePointerDown = (event: PointerEvent) => {
      const target = event.target as Node;
      if (rootRef.current?.contains(target) || menuRef.current?.contains(target)) return;
      close(false);
    };
    document.addEventListener('pointerdown', handlePointerDown, true);
    return () => document.removeEventListener('pointerdown', handlePointerDown, true);
  }, [open]);

  useLayoutEffect(() => {
    if (!open) return;
    const update = () => {
      const trigger = triggerRef.current;
      if (!trigger) return;
      const rect = trigger.getBoundingClientRect();
      const viewportW = window.innerWidth;
      const viewportH = window.innerHeight;
      const edge = 8;
      const gap = 8;
      const preferredWidth =
        variant === 'field'
          ? Math.max(rect.width, menuWidth ?? 260)
          : Math.max(menuWidth ?? 340, 240, rect.width);
      const width = Math.min(preferredWidth, viewportW - edge * 2);
      let left = align === 'end' ? rect.right - width : rect.left;
      left = Math.max(edge, Math.min(left, viewportW - width - edge));
      const above = rect.top - gap - edge;
      const below = viewportH - rect.bottom - gap - edge;
      const estimate = estimateMenuHeight(options, Boolean(menuTitle || menuMeta), showHint);
      let mode: 'top' | 'bottom';
      if (placement === 'top') {
        mode = 'top';
      } else if (placement === 'bottom') {
        mode = 'bottom';
      } else {
        mode = below >= estimate || below >= above ? 'bottom' : 'top';
      }
      const available = mode === 'top' ? above : below;
      const maxHeight = Math.max(120, Math.min(360, available));
      const next: MenuPosition =
        mode === 'top'
          ? { left, width, bottom: viewportH - rect.top + gap, maxHeight, mode }
          : { left, width, top: rect.bottom + gap, maxHeight, mode };
      setPosition((prev) => (prev && JSON.stringify(prev) === JSON.stringify(next) ? prev : next));
    };
    update();
    window.addEventListener('resize', update);
    window.addEventListener('scroll', update, true);
    return () => {
      window.removeEventListener('resize', update);
      window.removeEventListener('scroll', update, true);
    };
  }, [open, placement, menuWidth, align, variant, options, menuTitle, menuMeta, showHint]);

  useEffect(() => {
    if (!open || activeIndex < 0) return;
    const list = listRef.current;
    const option = list?.querySelector<HTMLElement>(`[data-option-index="${activeIndex}"]`);
    if (!list || !option) return;
    const top = option.offsetTop;
    const bottom = top + option.offsetHeight;
    if (top < list.scrollTop) {
      list.scrollTop = Math.max(0, top - 4);
    } else if (bottom > list.scrollTop + list.clientHeight) {
      list.scrollTop = bottom - list.clientHeight + 4;
    }
  }, [open, activeIndex]);

  const handleKeyDown = (event: KeyboardEvent<HTMLButtonElement>) => {
    if (disabled) return;
    switch (event.key) {
      case 'ArrowDown':
      case 'ArrowUp': {
        event.preventDefault();
        if (!open) {
          openMenu(event.key === 'ArrowDown' ? 1 : -1);
        } else {
          moveActive(event.key === 'ArrowDown' ? 1 : -1);
        }
        break;
      }
      case 'Enter':
      case ' ': {
        event.preventDefault();
        if (!open) {
          openMenu(1);
        } else if (activeIndex >= 0) {
          pick(activeIndex);
        }
        break;
      }
      case 'Escape': {
        if (open) {
          event.preventDefault();
          close(true);
        }
        break;
      }
      case 'Home': {
        if (open) {
          event.preventDefault();
          setActiveIndex(enabledIndexes[0] ?? -1);
        }
        break;
      }
      case 'End': {
        if (open) {
          event.preventDefault();
          setActiveIndex(enabledIndexes[enabledIndexes.length - 1] ?? -1);
        }
        break;
      }
      case 'Tab': {
        if (open) close(false);
        break;
      }
      default:
        break;
    }
  };

  const menuStyle: CSSProperties | null = position
    ? {
        left: position.left,
        width: position.width,
        maxHeight: position.maxHeight,
        ...(position.mode === 'top'
          ? { bottom: position.bottom }
          : { top: position.top }),
      }
    : null;

  const portalHost = triggerRef.current?.closest('dialog[open]') ?? document.body;

  return (
    <div
      ref={rootRef}
      className={`agent-select is-${variant}${className ? ` ${className}` : ''}`}
    >
      <button
        ref={triggerRef}
        type="button"
        className={`agent-select-trigger is-${variant}${open ? ' is-open' : ''}`}
        disabled={disabled}
        aria-label={ariaLabel}
        aria-haspopup="listbox"
        aria-expanded={open}
        aria-controls={open ? listId : undefined}
        aria-activedescendant={open && activeIndex >= 0 ? optionId(activeIndex) : undefined}
        title={triggerText}
        onClick={() => (open ? close(false) : openMenu(1))}
        onKeyDown={handleKeyDown}
      >
        {selected?.dot ? (
          <span
            className={`agent-select-dot is-${selected.dot}`}
            aria-hidden="true"
          />
        ) : null}
        <span className="agent-select-trigger-label">{triggerText}</span>
        <ChevronDown className="agent-select-chev" size={12} aria-hidden="true" />
      </button>
      {open && position && menuStyle
        ? createPortal(
            <div
              ref={menuRef}
              id={listId}
              role="listbox"
              aria-label={ariaLabel}
              className={`agent-select-menu is-${variant} is-${position.mode}`}
              style={menuStyle}
            >
              {menuTitle || menuMeta ? (
                <div className="agent-select-head">
                  <span className="agent-select-title">{menuTitle}</span>
                  {menuMeta ? <span className="agent-select-meta">{menuMeta}</span> : null}
                </div>
              ) : null}
              <div ref={listRef} className="agent-select-list">
                {options.map((option, index) => {
                  const isSelected = option.value === value;
                  const isActive = index === activeIndex;
                  return (
                    <button
                      key={option.value}
                      id={optionId(index)}
                      type="button"
                      role="option"
                      tabIndex={-1}
                      aria-selected={isSelected}
                      aria-disabled={option.disabled || undefined}
                      data-option-index={index}
                      className={[
                        'agent-select-option',
                        isSelected ? 'is-selected' : '',
                        isActive ? 'is-active' : '',
                        option.disabled ? 'is-disabled' : '',
                      ]
                        .filter(Boolean)
                        .join(' ')}
                      onMouseEnter={() => {
                        if (!option.disabled) setActiveIndex(index);
                      }}
                      onClick={() => pick(index)}
                    >
                      {variant === 'compact' ? (
                        <span
                          className={`agent-select-dot is-${option.dot ?? (option.disabled ? 'off' : 'ok')}`}
                          aria-hidden="true"
                        />
                      ) : null}
                      <span className="agent-select-option-main">
                        <span className="agent-select-option-label">{option.label}</span>
                        {option.detail ? (
                          <span className="agent-select-option-detail">{option.detail}</span>
                        ) : null}
                      </span>
                      <span className="agent-select-option-trail">
                        {option.badge ? (
                          <span
                            className={`agent-select-badge is-${option.badgeTone ?? 'muted'}`}
                          >
                            {option.badge}
                          </span>
                        ) : null}
                        {isSelected ? (
                          <Check className="agent-select-check" size={13} aria-hidden="true" />
                        ) : null}
                      </span>
                    </button>
                  );
                })}
              </div>
              {showHint ? (
                <div className="agent-select-hint" aria-hidden="true">
                  <span>{t('agent.selectHintUpDown')}</span>
                  <span>{t('agent.selectHintEnter')}</span>
                  <span>{t('agent.selectHintEsc')}</span>
                </div>
              ) : null}
            </div>,
            portalHost,
          )
        : null}
    </div>
  );
}
