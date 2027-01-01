import { Activity, Blocks, Compass, Home, Menu, Settings, Sparkles, SquareTerminal } from 'lucide-react';
import type { PageId } from '../types';

interface NavRailProps {
  activePage: PageId;
  expanded: boolean;
  onSelectPage: (page: PageId) => void;
  onToggleExpanded: () => void;
}

const PRIMARY_ITEMS: { id: PageId; label: string; icon: typeof Home }[] = [
  { id: 'home', label: '主页', icon: Home },
  { id: 'mods', label: '模组', icon: Blocks },
  { id: 'miyoushe', label: '米游社', icon: Compass },
  { id: 'gacha', label: '祈愿', icon: Sparkles },
  { id: 'agent', label: 'Agent', icon: SquareTerminal },
  { id: 'diagnostics', label: '诊断', icon: Activity },
];

export function NavRail({
  activePage,
  expanded,
  onSelectPage,
  onToggleExpanded,
}: NavRailProps) {
  return (
    <aside className={`nav-rail${expanded ? ' expanded' : ''}`} aria-label="主导航">
      <div className="nav-group">
        <button
          type="button"
          className="nav-item"
          title={expanded ? '收起导航' : '展开导航'}
          aria-label={expanded ? '收起导航' : '展开导航'}
          onClick={onToggleExpanded}
        >
          <Menu />
          <span className="nav-label">Spindle</span>
        </button>
        <div className="nav-divider" />
        {PRIMARY_ITEMS.map(({ id, label, icon: Icon }) => (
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
        ))}
      </div>
      <div className="nav-group">
        <button
          type="button"
          className={`nav-item${activePage === 'settings' ? ' active' : ''}`}
          title="设置"
          aria-current={activePage === 'settings' ? 'page' : undefined}
          onClick={() => onSelectPage('settings')}
        >
          <Settings />
          <span className="nav-label">设置</span>
        </button>
      </div>
    </aside>
  );
}
