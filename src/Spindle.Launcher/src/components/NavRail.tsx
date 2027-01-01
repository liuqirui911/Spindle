import { Activity, ArrowLeftRight, Blocks, Compass, Home, Menu, Settings, Sparkles, SquareTerminal } from 'lucide-react';
import { useI18n, type TranslationKey } from '../i18n';
import type { PageId } from '../types';

interface NavRailProps {
  activePage: PageId;
  expanded: boolean;
  onSelectPage: (page: PageId) => void;
  onToggleExpanded: () => void;
}

const PRIMARY_ITEMS: { id: PageId; labelKey: TranslationKey; icon: typeof Home }[] = [
  { id: 'home', labelKey: 'nav.home', icon: Home },
  { id: 'server', labelKey: 'nav.server', icon: ArrowLeftRight },
  { id: 'mods', labelKey: 'nav.mods', icon: Blocks },
  { id: 'miyoushe', labelKey: 'nav.miyoushe', icon: Compass },
  { id: 'gacha', labelKey: 'nav.gacha', icon: Sparkles },
  { id: 'agent', labelKey: 'nav.agent', icon: SquareTerminal },
  { id: 'diagnostics', labelKey: 'nav.diagnostics', icon: Activity },
];

export function NavRail({
  activePage,
  expanded,
  onSelectPage,
  onToggleExpanded,
}: NavRailProps) {
  const { t } = useI18n();
  return (
    <aside className={`nav-rail${expanded ? ' expanded' : ''}`} aria-label={t('nav.mainLabel')}>
      <div className="nav-group">
        <button
          type="button"
          className="nav-item"
          title={expanded ? t('nav.collapse') : t('nav.expand')}
          aria-label={expanded ? t('nav.collapse') : t('nav.expand')}
          onClick={onToggleExpanded}
        >
          <Menu />
          <span className="nav-label">Spindle</span>
        </button>
        <div className="nav-divider" />
        {PRIMARY_ITEMS.map(({ id, labelKey, icon: Icon }) => {
          const label = t(labelKey);
          return (
            <button
              key={id}
              type="button"
              className={`nav-item${activePage === id ? ' active' : ''}`}
              title={label}
              aria-current={activePage === id ? 'page' : undefined}
              onClick={() => onSelectPage(id)}
            >
              <Icon />
              <span className="nav-label">{label}</span>
            </button>
          );
        })}
      </div>
      <div className="nav-group">
        <button
          type="button"
          className={`nav-item${activePage === 'settings' ? ' active' : ''}`}
          title={t('nav.settings')}
          aria-current={activePage === 'settings' ? 'page' : undefined}
          onClick={() => onSelectPage('settings')}
        >
          <Settings />
          <span className="nav-label">{t('nav.settings')}</span>
        </button>
      </div>
    </aside>
  );
}
