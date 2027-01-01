#include "overlay_i18n.hpp"

#include "spindle_util.hpp"

#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#include <gdiplus.h>

#include <array>
#include <cctype>
#include <memory>

namespace spindle::overlay::i18n {
namespace {

constexpr size_t kLangCount = static_cast<size_t>(Lang::Count);
constexpr size_t kStrCount = static_cast<size_t>(StrId::Count);

struct LangEntry {
    Lang lang;
    const char* code;
    const char* native_name;
};

constexpr std::array<LangEntry, kLangCount> kLangEntries = {{
    {Lang::ZhCn, "zh-CN", "简体中文"},
    {Lang::ZhTw, "zh-TW", "繁體中文"},
    {Lang::EnUs, "en-US", "English"},
    {Lang::JaJp, "ja-JP", "日本語"},
    {Lang::KoKr, "ko-KR", "한국어"},
    {Lang::FrFr, "fr-FR", "Français"},
    {Lang::DeDe, "de-DE", "Deutsch"},
    {Lang::EsEs, "es-ES", "Español"},
    {Lang::RuRu, "ru-RU", "Русский"},
}};

constexpr std::array<const char*, kLangCount + 1> kCycleOrder = {
    "auto", "zh-CN", "zh-TW", "en-US", "ja-JP", "ko-KR", "fr-FR", "de-DE", "es-ES", "ru-RU"
};

std::string LowerAsciiTrim(std::string_view raw) {
    size_t b = 0;
    while (b < raw.size() && (raw[b] == ' ' || raw[b] == '\t' || raw[b] == '\r' || raw[b] == '\n')) ++b;
    size_t e = raw.size();
    while (e > b && (raw[e - 1] == ' ' || raw[e - 1] == '\t' || raw[e - 1] == '\r' || raw[e - 1] == '\n')) --e;
    std::string out;
    out.reserve(e - b);
    for (size_t i = b; i < e; ++i) {
        char c = raw[i];
        if (c == '_') c = '-';
        out.push_back(static_cast<char>(std::tolower(static_cast<unsigned char>(c))));
    }
    return out;
}

bool TryParseLocaleTag(std::string_view raw, Lang& out) {
    const std::string tag = LowerAsciiTrim(raw);
    if (tag.empty()) return false;
    if (tag.rfind("zh-hant", 0) == 0 || tag.rfind("zh-tw", 0) == 0 ||
        tag.rfind("zh-hk", 0) == 0 || tag.rfind("zh-mo", 0) == 0) {
        out = Lang::ZhTw;
        return true;
    }
    if (tag.rfind("zh", 0) == 0) {
        out = Lang::ZhCn;
        return true;
    }
    if (tag.rfind("ja", 0) == 0) {
        out = Lang::JaJp;
        return true;
    }
    if (tag.rfind("ko", 0) == 0) {
        out = Lang::KoKr;
        return true;
    }
    if (tag.rfind("fr", 0) == 0) {
        out = Lang::FrFr;
        return true;
    }
    if (tag.rfind("de", 0) == 0) {
        out = Lang::DeDe;
        return true;
    }
    if (tag.rfind("es", 0) == 0) {
        out = Lang::EsEs;
        return true;
    }
    if (tag.rfind("ru", 0) == 0) {
        out = Lang::RuRu;
        return true;
    }
    if (tag.rfind("en", 0) == 0) {
        out = Lang::EnUs;
        return true;
    }
    return false;
}

// Each table is indexed by StrId. All 9 locales have complete entries.
constexpr std::array<const char*, kStrCount> kZhCn = {
    "已开启",
    "已关闭",
    "开关",
    "按键",
    "文本",
    "加载器",
    "界面缩放、UID 隐藏、语言与运行时开关。默认 PAUSE 为游戏本体未占用按键。",
    "界面缩放",
    "默认 85% · 范围 65–100% · 点击数值可直输",
    "界面开关按键",
    "默认 PAUSE · 游戏本体未占用 · 兜底 CTRL + HOME 固定",
    "隐藏游戏 UID",
    "隐藏右下角 UID 文本 · 即时生效",
    "界面语言",
    "点击切换语言（右键反向）· 写入 loader_ui.txt 并即时生效",
    "界面开关 · 运行时",
    "Loader · 系统",
    "跟随系统",
    "写入配置失败",
    "写入配置失败：{0}",
    "写入 loader_ui.txt 失败",
    "已保存界面缩放：{0}%",
    "已保存界面开关：{0}",
    "已保存{0}：{1}",
    "已开启 {0}",
    "已关闭 {0}",
    "已保存按键：{0}",
    "已开启 UID 隐藏",
    "已关闭 UID 隐藏",
    "已切换语言：{0}",
    "触发模式：按住生效（Hold）",
    "触发模式：切换开关（Toggle）",
    "已取消按键绑定",
    "请按一个普通按键（Esc 取消）",
    "请按下新的按键（Esc 取消）",
    "已恢复默认按键：{0}",
    "请输入数值：Enter 保存 · Esc 取消",
    "请输入有效数值 · Esc 取消",
    "数值未更改",
    "输入无效，已恢复原值",
    "已取消数值编辑",
    "已清空文本，输入后按 Enter 保存",
    "已清空数值，输入后按 Enter 保存",
    "TAB 循环：{0}",
    "兜底热键 CTRL + HOME 生效",
    "打开 / 关闭",
    "兜底",
    "重新绑定",
    "按新键…",
    "游戏实际目标帧率",
    "界面呈现帧率",
    "视野角度",
    "D3D11 Present 计数",
    "CameraStateData.fov · 垂直 FOV",
    "已加载 Mod",
    "界面分辨率",
    "D3D11 交换链后台缓冲",
    "Open / Mod UI 共用",
    "**松手或直输后立即生效**：写入 fps_unlock.txt，下一帧由 Mod 热重载并调整帧率与 FOV。",
    "点击右侧数值读数可直输（帧率 30–360，视野 20–120°）；Enter 保存、Esc 取消、右键清空。",
    "**取消五星大招霸屏动画**：拦截 EventCamera 特写镜头；也会跳过部分剧情/首领强制镜头。",
    "**更改即时生效**：写入 loader_ui.txt 并重排界面；默认界面缩放 85%。",
    "**开关与兜底**：PAUSE 为默认开关，游戏本体未占用；CTRL + HOME 为不可覆盖的兜底组合键。",
    "**语言设置**：点击「界面语言」行循环切换（右键反向），并同步各模组多语言 schema。",
    "激活后拦截游戏键鼠输入，角色保持原地；再次按下开关按键返回角色视角。",
    "**按键触发模式**：Shift + 点击「重新绑定」在 Toggle / Hold 间切换；Hold 模式的键帽底部带下划线。",
    "更改即时写入配置并热重载",
    "编辑数值：Enter 保存 · Esc 取消 · 右键清空",
    "正在绑定按键：请按下新按键，Esc 取消",
    "切换页面",
    "关闭",
    "已注入 · 按",
    "打开菜单",
    "兜底",
};

constexpr std::array<const char*, kStrCount> kZhTw = {
    "已開啟",
    "已關閉",
    "開關",
    "按鍵",
    "文字",
    "載入器",
    "介面縮放、UID 隱藏、語言與執行期開關。預設 PAUSE 為遊戲本體未佔用按鍵。",
    "介面縮放",
    "預設 85% · 範圍 65–100% · 點擊數值可直輸",
    "介面開關按鍵",
    "預設 PAUSE · 遊戲本體未佔用 · 備用 CTRL + HOME 固定",
    "隱藏遊戲 UID",
    "隱藏右下角 UID 文字 · 即時生效",
    "介面語言",
    "點擊切換語言（右鍵反向）· 寫入 loader_ui.txt 並即時生效",
    "介面開關 · 執行期",
    "Loader · 系統",
    "跟隨系統",
    "寫入設定失敗",
    "寫入設定失敗：{0}",
    "寫入 loader_ui.txt 失敗",
    "已儲存介面縮放：{0}%",
    "已儲存介面開關：{0}",
    "已儲存{0}：{1}",
    "已開啟 {0}",
    "已關閉 {0}",
    "已儲存按鍵：{0}",
    "已開啟 UID 隱藏",
    "已關閉 UID 隱藏",
    "已切換語言：{0}",
    "觸發模式：按住生效（Hold）",
    "觸發模式：切換開關（Toggle）",
    "已取消按鍵綁定",
    "請按一個一般按鍵（Esc 取消）",
    "請按下新的按鍵（Esc 取消）",
    "已恢復預設按鍵：{0}",
    "請輸入數值：Enter 儲存 · Esc 取消",
    "請輸入有效數值 · Esc 取消",
    "數值未變更",
    "輸入無效，已恢復原值",
    "已取消數值編輯",
    "已清空文字，輸入後按 Enter 儲存",
    "已清空數值，輸入後按 Enter 儲存",
    "TAB 循環：{0}",
    "備用熱鍵 CTRL + HOME 生效",
    "開啟 / 關閉",
    "備用",
    "重新綁定",
    "按新鍵…",
    "遊戲實際目標幀率",
    "介面呈現幀率",
    "視野角度",
    "D3D11 Present 計數",
    "CameraStateData.fov · 垂直 FOV",
    "已載入 Mod",
    "介面解析度",
    "D3D11 交換鏈後台緩衝",
    "Open / Mod UI 共用",
    "**放開或直輸後立即生效**：寫入 fps_unlock.txt，下一幀由 Mod 熱重載並調整幀率與 FOV。",
    "點擊右側數值讀數可直輸（幀率 30–360，視野 20–120°）；Enter 儲存、Esc 取消、右鍵清空。",
    "**取消五星大招霸屏動畫**：攔截 EventCamera 特寫鏡頭；也會略過部分劇情/首領強制鏡頭。",
    "**變更即時生效**：寫入 loader_ui.txt 並重排介面；預設介面縮放 85%。",
    "**開關與備用**：PAUSE 為預設開關，遊戲本體未佔用；CTRL + HOME 為不可覆蓋的備用組合鍵。",
    "**語言設定**：點擊「介面語言」列循環切換（右鍵反向），並同步各模組多語言 schema。",
    "啟用後攔截遊戲鍵鼠輸入，角色保持原地；再次按下開關按鍵返回角色視角。",
    "**按鍵觸發模式**：Shift + 點擊「重新綁定」在 Toggle / Hold 間切換；Hold 模式的鍵帽底部帶底線。",
    "變更即時寫入設定並熱重載",
    "編輯數值：Enter 儲存 · Esc 取消 · 右鍵清空",
    "正在綁定按鍵：請按下新按鍵，Esc 取消",
    "切換頁面",
    "關閉",
    "已注入 · 按",
    "開啟選單",
    "備用",
};

constexpr std::array<const char*, kStrCount> kEnUs = {
    "ON",
    "OFF",
    "Toggle",
    "Key",
    "Text",
    "Loader",
    "UI scale, UID hiding, language, and runtime controls. PAUSE is unused by the game.",
    "UI Scale",
    "Default 85% · range 65–100% · click value to type",
    "Overlay Toggle Key",
    "Default PAUSE · unused by game · fixed fallback CTRL + HOME",
    "Hide In-Game UID",
    "Hide bottom-right UID text · applies immediately",
    "Interface Language",
    "Click to cycle language (right-click reverse) · saved to loader_ui.txt",
    "Overlay · Runtime",
    "Loader · System",
    "System",
    "Config write failed",
    "Failed to write config: {0}",
    "Failed to write loader_ui.txt",
    "Saved UI scale: {0}%",
    "Saved overlay key: {0}",
    "Saved {0}: {1}",
    "Enabled {0}",
    "Disabled {0}",
    "Saved key: {0}",
    "UID hiding enabled",
    "UID hiding disabled",
    "Language: {0}",
    "Trigger mode: Hold",
    "Trigger mode: Toggle",
    "Key binding cancelled",
    "Press a regular key (Esc to cancel)",
    "Press a new key (Esc to cancel)",
    "Reset to default key: {0}",
    "Type a number: Enter to save · Esc to cancel",
    "Enter a valid number · Esc to cancel",
    "Value unchanged",
    "Invalid input, restored",
    "Edit cancelled",
    "Text cleared; type and press Enter",
    "Value cleared; type and press Enter",
    "TAB: {0}",
    "Fallback hotkey CTRL + HOME active",
    "Toggle",
    "Fallback",
    "Rebind",
    "Press…",
    "Game Target FPS",
    "Overlay Present FPS",
    "Field of View",
    "D3D11 Present count",
    "CameraStateData.fov · vertical",
    "Loaded Mods",
    "UI Resolution",
    "D3D11 swapchain backbuffer",
    "Shared Open / Mod UI",
    "**Instant apply**: writes fps_unlock.txt and hot-reloads FPS and FOV next frame.",
    "Click the value readout to type directly (FPS 30–360, FOV 20–120°); Enter saves, Esc cancels.",
    "**Skip Burst Camera**: intercepts 5-star EventCamera close-ups; also skips some story/boss cuts.",
    "**Instant apply**: writes loader_ui.txt and relayouts immediately; default scale 85%.",
    "**Keys**: PAUSE toggles the overlay; CTRL + HOME is the non-overridable fallback shortcut.",
    "**Language**: click Interface Language to cycle (right-click reverse) across all mod schemas.",
    "Blocks game keyboard/mouse while active; press the toggle key again to return to your character.",
    "**Trigger mode**: Shift + click Rebind to toggle Toggle / Hold; Hold displays an underlined keycap.",
    "Changes save immediately and hot-reload",
    "Editing value: Enter save · Esc cancel · Right-click clear",
    "Binding key: press a new key, Esc to cancel",
    "Switch tab",
    "Close",
    "Injected · Press",
    "to open",
    "Fallback",
};

constexpr std::array<const char*, kStrCount> kJaJp = {
    "オン",
    "オフ",
    "切替",
    "キー",
    "テキスト",
    "ローダー",
    "表示倍率、UID 非表示、言語、実行時設定。既定値 PAUSE はゲーム未使用キーです。",
    "UI スケール",
    "既定 85% · 範囲 65–100% · 数値クリックで直接入力",
    "オーバーレイ切替キー",
    "既定 PAUSE · ゲーム未使用 · 予備 CTRL + HOME 固定",
    "ゲーム内 UID を隠す",
    "右下の UID テキストを非表示 · 即時反映",
    "表示言語",
    "クリックで切替（右クリック逆順）· loader_ui.txt に保存",
    "UI 設定 · 実行時",
    "Loader · システム",
    "システム",
    "設定書き込み失敗",
    "設定の書き込みに失敗: {0}",
    "loader_ui.txt の書き込みに失敗",
    "UI スケールを保存: {0}%",
    "切替キーを保存: {0}",
    "{0} を保存: {1}",
    "{0} を有効化",
    "{0} を無効化",
    "キーを保存: {0}",
    "UID 非表示を有効化",
    "UID 非表示を無効化",
    "言語を変更: {0}",
    "動作モード: 長押し（Hold）",
    "動作モード: 切替（Toggle）",
    "キー割当をキャンセルしました",
    "通常のキーを押してください（Esc 取消）",
    "新しいキーを押してください（Esc 取消）",
    "既定キーにリセット: {0}",
    "数値を入力: Enter 保存 · Esc 取消",
    "有効な数値を入力してください · Esc 取消",
    "値は変更されていません",
    "無効な入力のため元に戻しました",
    "編集をキャンセルしました",
    "テキストを消去しました。入力後 Enter",
    "数値を消去しました。入力後 Enter",
    "TAB 切替: {0}",
    "予備ホットキー CTRL + HOME が有効になりました",
    "開閉",
    "予備",
    "再割当",
    "入力中…",
    "ゲーム目標 FPS",
    "UI 描画 FPS",
    "視野角 (FOV)",
    "D3D11 Present 計測",
    "CameraStateData.fov · 垂直",
    "読込済み Mod",
    "UI 解像度",
    "D3D11 バックバッファ",
    "Open / Mod UI 共通",
    "**即時反映**: fps_unlock.txt に保存し、次フレームで FPS と FOV を更新します。",
    "右の数値をクリックで直接入力可能（FPS 30–360、FOV 20–120°）。Enter 保存、Esc 取消。",
    "**元素爆発カメラ回避**: EventCamera 演出を抑制します（一部イベント映像も対象）。",
    "**即時反映**: loader_ui.txt に保存して再配置します（既定スケール 85%）。",
    "**予備キー**: PAUSE が既定。CTRL + HOME は上書き不可の予備ショートカットです。",
    "**言語設定**: 「表示言語」をクリックして循環切替（右クリック逆順）します。",
    "有効時はゲーム入力を遮断します。もう一度キーを押すと通常操作に戻ります。",
    "**動作モード**: Shift + 再割当クリックで Toggle / Hold 切替（Hold は下線付き）。",
    "変更は即時保存され熱リロードされます",
    "編集中: Enter 保存 · Esc 取消 · 右クリック消去",
    "キー割当中: 新しいキーを押してください（Esc 取消）",
    "ページ切替",
    "閉じる",
    "注入完了 ·",
    "で開く",
    "予備",
};

constexpr std::array<const char*, kStrCount> kKoKr = {
    "켜짐",
    "꺼짐",
    "토글",
    "키",
    "텍스트",
    "로더",
    "UI 배율, UID 숨기기, 언어 및 런타임 설정. PAUSE는 게임에서 미사용 키입니다.",
    "UI 배율",
    "기본 85% · 범위 65–100% · 수치 클릭으로 직접 입력",
    "오버레이 토글 키",
    "기본 PAUSE · 게임 미사용 · 예비 CTRL + HOME 고정",
    "게임 내 UID 숨기기",
    "우측 하단 UID 텍스트 숨김 · 즉시 적용",
    "인터페이스 언어",
    "클릭하여 순환 전환(우클릭 역순) · loader_ui.txt 저장",
    "오버레이 · 런타임",
    "Loader · 시스템",
    "시스템",
    "설정 저장 실패",
    "설정 저장 실패: {0}",
    "loader_ui.txt 저장 실패",
    "UI 배율 저장: {0}%",
    "토글 키 저장: {0}",
    "{0} 저장됨: {1}",
    "{0} 활성화",
    "{0} 비활성화",
    "키 저장됨: {0}",
    "UID 숨기기 켜짐",
    "UID 숨기기 꺼짐",
    "언어 변경: {0}",
    "동작 모드: 누르기 유지(Hold)",
    "동작 모드: 토글(Toggle)",
    "키 바인딩이 취소되었습니다",
    "일반 키를 누르세요 (Esc 취소)",
    "새 키를 누르세요 (Esc 취소)",
    "기본 키로 복원: {0}",
    "숫자 입력: Enter 저장 · Esc 취소",
    "유효한 숫자를 입력하세요 · Esc 취소",
    "변경된 값이 없습니다",
    "입력이 잘못되어 복원했습니다",
    "편집이 취소되었습니다",
    "텍스트 비움: 입력 후 Enter",
    "수치 비움: 입력 후 Enter",
    "TAB 전환: {0}",
    "예비 단축키 CTRL + HOME 활성화",
    "열기 / 닫기",
    "예비",
    "재지정",
    "입력…",
    "게임 목표 FPS",
    "UI 표시 FPS",
    "시야각 (FOV)",
    "D3D11 Present 측정",
    "CameraStateData.fov · 수직",
    "로드된 Mod",
    "UI 해상도",
    "D3D11 백버퍼",
    "Open / Mod UI 공용",
    "**즉시 적용**: fps_unlock.txt에 저장되며 다음 프레임에 FPS와 FOV가 반영됩니다.",
    "우측 수치를 클릭해 직접 입력 (FPS 30–360, FOV 20–120°); Enter 저장, Esc 취소.",
    "**궁극기 연출 생략**: EventCamera 클로즈업을 건너뜁니다 (일부 스토리/보스 연출 포함).",
    "**즉시 적용**: loader_ui.txt에 저장하고 UI를 재배치합니다 (기본 배율 85%).",
    "**예비 단축키**: PAUSE가 기본 키이며 CTRL + HOME은 고정 예비 키입니다.",
    "**언어 설정**: 인터페이스 언어를 클릭해 순환 전환(우클릭 역순)합니다.",
    "활성화 시 게임 입력을 차단하며 다시 누르면 캐릭터 조작으로 돌아갑니다.",
    "**동작 모드**: Shift + 재지정 클릭으로 Toggle / Hold 전환 (Hold는 밑줄 표시).",
    "변경 사항은 즉시 저장 및 리로드됩니다",
    "편집 중: Enter 저장 · Esc 취소 · 우클릭 비우기",
    "키 지정 중: 새 키를 누르세요 (Esc 취소)",
    "탭 전환",
    "닫기",
    "주입 완료 ·",
    "메뉴 열기",
    "예비",
};

constexpr std::array<const char*, kStrCount> kFrFr = {
    "ON",
    "OFF",
    "Bascule",
    "Touche",
    "Texte",
    "Chargeur",
    "Échelle UI, masquage UID, langue et options runtime. PAUSE n'est pas utilisé par le jeu.",
    "Échelle UI",
    "85% par défaut · 65–100% · cliquez pour saisir",
    "Touche d'affichage",
    "PAUSE par défaut · secours fixe CTRL + HOME",
    "Masquer l'UID en jeu",
    "Masque le texte UID en bas à droite · immédiat",
    "Langue de l'interface",
    "Cliquez pour changer (clic droit inversé) · loader_ui.txt",
    "Superposition · Runtime",
    "Loader · Système",
    "Système",
    "Échec d'écriture",
    "Échec d'écriture : {0}",
    "Échec d'écriture de loader_ui.txt",
    "Échelle enregistrée : {0}%",
    "Touche enregistrée : {0}",
    "Enregistré {0} : {1}",
    "Activé : {0}",
    "Désactivé : {0}",
    "Touche enregistrée : {0}",
    "Masquage UID activé",
    "Masquage UID désactivé",
    "Langue : {0}",
    "Mode : Maintenir (Hold)",
    "Mode : Bascule (Toggle)",
    "Assignation annulée",
    "Appuyez sur une touche standard (Échap annuler)",
    "Appuyez sur une nouvelle touche (Échap annuler)",
    "Touche réinitialisée : {0}",
    "Saisissez un nombre : Entrée valider · Échap annuler",
    "Nombre invalide · Échap annuler",
    "Valeur inchangée",
    "Saisie invalide, valeur restaurée",
    "Édition annulée",
    "Texte effacé ; saisissez puis Entrée",
    "Valeur effacée ; saisissez puis Entrée",
    "TAB : {0}",
    "Raccourci de secours CTRL + HOME activé",
    "Afficher",
    "Secours",
    "Changer",
    "Touche…",
    "FPS cible jeu",
    "FPS overlay",
    "Champ de vision",
    "Compteur D3D11 Present",
    "CameraStateData.fov · vertical",
    "Mods chargés",
    "Résolution UI",
    "Backbuffer D3D11",
    "Open / Mod UI",
    "**Application immédiate** : écrit fps_unlock.txt et recharge FPS/FOV à l'image suivante.",
    "Cliquez la valeur pour saisir (FPS 30–360, FOV 20–120°) ; Entrée valide, Échap annule.",
    "**Ignorer caméra d'éclat** : intercepte EventCamera (affecte aussi certaines cinématiques).",
    "**Application immédiate** : écrit loader_ui.txt et réorganise l'UI (85% par défaut).",
    "**Raccourcis** : PAUSE bascule le menu ; CTRL + HOME reste le secours fixe.",
    "**Langue** : cliquez sur Langue pour faire défiler (clic droit inversé) sur tous les mods.",
    "Bloque clavier/souris du jeu tant que le mode est actif ; réappuyez pour revenir.",
    "**Mode de déclenchement** : Maj + clic sur Changer pour Toggle / Hold (souligné).",
    "Enregistrement et rechargement immédiats",
    "Édition : Entrée valider · Échap annuler · Clic droit vider",
    "Assignation : appuyez sur une touche, Échap annuler",
    "Onglet",
    "Fermer",
    "Injecté ·",
    "ouvrir",
    "Secours",
};

constexpr std::array<const char*, kStrCount> kDeDe = {
    "EIN",
    "AUS",
    "Schalter",
    "Taste",
    "Text",
    "Loader",
    "UI-Skalierung, UID-Ausblendung, Sprache und Laufzeitoptionen. PAUSE ist im Spiel unbelegt.",
    "UI-Skalierung",
    "Standard 85% · 65–100% · Wert anklicken zum Tippen",
    "Overlay-Taste",
    "Standard PAUSE · festes Fallback STRG + POS1",
    "Spiel-UID ausblenden",
    "Blendet UID unten rechts aus · sofort aktiv",
    "Sprache",
    "Klicken zum Wechseln (Rechtsklick zurück) · loader_ui.txt",
    "Overlay · Laufzeit",
    "Loader · System",
    "System",
    "Schreibfehler",
    "Speichern fehlgeschlagen: {0}",
    "loader_ui.txt konnte nicht gespeichert werden",
    "UI-Skalierung gespeichert: {0}%",
    "Overlay-Taste gespeichert: {0}",
    "Gespeichert {0}: {1}",
    "Aktiviert: {0}",
    "Deaktiviert: {0}",
    "Taste gespeichert: {0}",
    "UID-Ausblendung ein",
    "UID-Ausblendung aus",
    "Sprache: {0}",
    "Auslösemodus: Halten (Hold)",
    "Auslösemodus: Umschalten (Toggle)",
    "Tastenbelegung abgebrochen",
    "Bitte reguläre Taste drücken (Esc Abbruch)",
    "Neue Taste drücken (Esc Abbruch)",
    "Auf Standardtaste zurückgesetzt: {0}",
    "Zahl eingeben: Enter speichern · Esc Abbruch",
    "Ungültige Zahl · Esc Abbruch",
    "Wert unverändert",
    "Ungültige Eingabe, wiederhergestellt",
    "Bearbeitung abgebrochen",
    "Text geleert; tippen und Enter drücken",
    "Wert geleert; tippen und Enter drücken",
    "TAB: {0}",
    "Fallback STRG + POS1 aktiviert",
    "Umschalten",
    "Fallback",
    "Neu",
    "Taste…",
    "Spiel-Ziel-FPS",
    "Overlay-FPS",
    "Sichtfeld (FOV)",
    "D3D11-Present-Zähler",
    "CameraStateData.fov · vertikal",
    "Geladene Mods",
    "UI-Auflösung",
    "D3D11-Backbuffer",
    "Open / Mod UI",
    "**Sofort aktiv**: schreibt fps_unlock.txt und lädt FPS/FOV im nächsten Frame neu.",
    "Wert rechts anklicken (FPS 30–360, FOV 20–120°); Enter speichert, Esc bricht ab.",
    "**Burst-Kamera überspringen**: blockiert EventCamera (betrifft auch manche Szenen).",
    "**Sofort aktiv**: schreibt loader_ui.txt und ordnet die UI neu (Standard 85%).",
    "**Tasten**: PAUSE schaltet um; STRG + POS1 ist das feste Fallback.",
    "**Sprache**: Zeile anklicken zum Wechseln (Rechtsklick zurück) für alle Mod-Schemas.",
    "Blockiert Spieleingaben solange aktiv; erneut drücken kehrt zum Charakter zurück.",
    "**Modus**: Umschalt + Klick auf Neu wechselt Toggle / Hold (unterstrichen).",
    "Änderungen werden sofort gespeichert",
    "Bearbeiten: Enter speichern · Esc Abbruch · Rechtsklick leeren",
    "Tastenzuweisung: neue Taste drücken, Esc Abbruch",
    "Seite",
    "Schließen",
    "Injiziert ·",
    "öffnen",
    "Fallback",
};

constexpr std::array<const char*, kStrCount> kEsEs = {
    "ON",
    "OFF",
    "Interruptor",
    "Tecla",
    "Texto",
    "Cargador",
    "Escala UI, ocultación de UID, idioma y opciones. PAUSE no está asignada por el juego.",
    "Escala de interfaz",
    "85% por defecto · 65–100% · clic para escribir",
    "Tecla del overlay",
    "PAUSE por defecto · respaldo fijo CTRL + INICIO",
    "Ocultar UID del juego",
    "Oculta el UID inferior derecho · inmediato",
    "Idioma de interfaz",
    "Clic para cambiar (clic derecho inverso) · loader_ui.txt",
    "Overlay · Runtime",
    "Loader · Sistema",
    "Sistema",
    "Error al escribir",
    "No se pudo guardar: {0}",
    "No se pudo escribir loader_ui.txt",
    "Escala guardada: {0}%",
    "Tecla guardada: {0}",
    "Guardado {0}: {1}",
    "Activado: {0}",
    "Desactivado: {0}",
    "Tecla guardada: {0}",
    "UID oculto activado",
    "UID oculto desactivado",
    "Idioma: {0}",
    "Modo: Mantener (Hold)",
    "Modo: Alternar (Toggle)",
    "Asignación cancelada",
    "Pulsa una tecla normal (Esc cancelar)",
    "Pulsa una nueva tecla (Esc cancelar)",
    "Tecla restablecida: {0}",
    "Escribe un número: Enter guardar · Esc cancelar",
    "Número no válido · Esc cancelar",
    "Valor sin cambios",
    "Entrada no válida, restaurado",
    "Edición cancelada",
    "Texto vaciado; escribe y pulsa Enter",
    "Valor vaciado; escribe y pulsa Enter",
    "TAB: {0}",
    "Respaldo CTRL + INICIO activo",
    "Alternar",
    "Respaldo",
    "Cambiar",
    "Tecla…",
    "FPS objetivo juego",
    "FPS del overlay",
    "Campo de visión",
    "Contador D3D11 Present",
    "CameraStateData.fov · vertical",
    "Mods cargados",
    "Resolución UI",
    "Backbuffer D3D11",
    "Open / Mod UI",
    "**Inmediato**: guarda fps_unlock.txt y recarga FPS y FOV en el siguiente fotograma.",
    "Haz clic en el valor para escribir (FPS 30–360, FOV 20–120°); Enter guarda, Esc cancela.",
    "**Omitir cámara de definitiva**: omite EventCamera (afecta a algunas escenas).",
    "**Inmediato**: guarda loader_ui.txt y reorganiza la interfaz (85% por defecto).",
    "**Teclas**: PAUSE alterna el panel; CTRL + INICIO es el respaldo fijo.",
    "**Idioma**: haz clic para ciclar (clic derecho inverso) en todos los esquemas.",
    "Bloquea la entrada del juego mientras está activo; vuelve a pulsar para salir.",
    "**Modo**: Mayús + clic en Cambiar alterna Toggle / Hold (tecla subrayada).",
    "Los cambios se guardan y recargan al instante",
    "Editando: Enter guardar · Esc cancelar · Clic derecho limpiar",
    "Asignando: pulsa una nueva tecla, Esc cancelar",
    "Pestaña",
    "Cerrar",
    "Inyectado ·",
    "abrir",
    "Respaldo",
};

constexpr std::array<const char*, kStrCount> kRuRu = {
    "ВКЛ",
    "ВЫКЛ",
    "Перекл.",
    "Клавиша",
    "Текст",
    "Загрузчик",
    "Масштаб UI, скрытие UID, язык и параметры среды. PAUSE не занята игрой.",
    "Масштаб интерфейса",
    "По умолчанию 85% · 65–100% · клик для ввода",
    "Клавиша оверлея",
    "По умолчанию PAUSE · резерв CTRL + HOME",
    "Скрыть UID в игре",
    "Скрывает UID в правом нижнем углу · сразу",
    "Язык интерфейса",
    "Клик для смены (ПКМ назад) · loader_ui.txt",
    "Оверлей · Среда",
    "Loader · Система",
    "Система",
    "Ошибка записи",
    "Не удалось записать: {0}",
    "Не удалось записать loader_ui.txt",
    "Масштаб сохранён: {0}%",
    "Клавиша сохранена: {0}",
    "Сохранено {0}: {1}",
    "Включено: {0}",
    "Отключено: {0}",
    "Клавиша сохранена: {0}",
    "Скрытие UID включено",
    "Скрытие UID отключено",
    "Язык: {0}",
    "Режим: Удержание (Hold)",
    "Режим: Переключение (Toggle)",
    "Назначение клавиши отменено",
    "Нажмите обычную клавишу (Esc отмена)",
    "Нажмите новую клавишу (Esc отмена)",
    "Сброшено по умолчанию: {0}",
    "Введите число: Enter сохранить · Esc отмена",
    "Введите корректное число · Esc отмена",
    "Значение не изменилось",
    "Неверный ввод, восстановлено",
    "Редактирование отменено",
    "Текст очищен; введите и нажмите Enter",
    "Значение очищено; введите и нажмите Enter",
    "TAB: {0}",
    "Активна резервная клавиша CTRL + HOME",
    "Открыть",
    "Резерв",
    "Сменить",
    "Жду…",
    "Целевой FPS игры",
    "FPS оверлея",
    "Поле зрения (FOV)",
    "Счётчик D3D11 Present",
    "CameraStateData.fov · верт.",
    "Загружено модов",
    "Разрешение UI",
    "Бэкбуфер D3D11",
    "Open / Mod UI",
    "**Сразу**: сохраняет fps_unlock.txt и обновляет FPS/FOV в следующем кадре.",
    "Кликните значение для ввода (FPS 30–360, FOV 20–120°); Enter сохраняет, Esc отменяет.",
    "**Пропуск камеры ульты**: перехватывает EventCamera (затрагивает часть сцен).",
    "**Сразу**: сохраняет loader_ui.txt и перестраивает UI (по умолчанию 85%).",
    "**Клавиши**: PAUSE открывает меню; CTRL + HOME — фиксированный резерв.",
    "**Язык**: кликните для циклической смены (ПКМ назад) для всех схем модов.",
    "Блокирует ввод игры; нажмите снова, чтобы вернуться к персонажу.",
    "**Режим**: Shift + клик по «Сменить» переключает Toggle / Hold (подчёркивание).",
    "Изменения сразу сохраняются и применяются",
    "Ввод: Enter сохранить · Esc отмена · ПКМ очистить",
    "Назначение: нажмите новую клавишу, Esc отмена",
    "Вкладка",
    "Закрыть",
    "Внедрено ·",
    "открыть",
    "Резерв",
};

constexpr std::array<const std::array<const char*, kStrCount>*, kLangCount> kTables = {
    &kZhCn, &kZhTw, &kEnUs, &kJaJp, &kKoKr, &kFrFr, &kDeDe, &kEsEs, &kRuRu
};

}  // namespace

std::string NormalizeLanguageSetting(std::string_view raw) {
    const std::string tag = LowerAsciiTrim(raw);
    if (tag.empty() || tag == "auto" || tag == "system") return "auto";
    Lang parsed = Lang::EnUs;
    if (TryParseLocaleTag(tag, parsed)) return LanguageCode(parsed);
    return "auto";
}

Lang DetectSystemLanguage() {
    wchar_t locale_name[LOCALE_NAME_MAX_LENGTH]{};
    if (GetUserDefaultLocaleName(locale_name, LOCALE_NAME_MAX_LENGTH) > 0) {
        const std::string utf8 = util::WideToUtf8(locale_name);
        Lang detected = Lang::EnUs;
        if (TryParseLocaleTag(utf8, detected)) return detected;
    }
    const LANGID lang_id = GetUserDefaultUILanguage();
    switch (PRIMARYLANGID(lang_id)) {
        case LANG_CHINESE: {
            const WORD sub = SUBLANGID(lang_id);
            if (sub == SUBLANG_CHINESE_TRADITIONAL || sub == SUBLANG_CHINESE_HONGKONG ||
                sub == SUBLANG_CHINESE_MACAU) {
                return Lang::ZhTw;
            }
            return Lang::ZhCn;
        }
        case LANG_JAPANESE: return Lang::JaJp;
        case LANG_KOREAN: return Lang::KoKr;
        case LANG_FRENCH: return Lang::FrFr;
        case LANG_GERMAN: return Lang::DeDe;
        case LANG_SPANISH: return Lang::EsEs;
        case LANG_RUSSIAN: return Lang::RuRu;
        default: return Lang::EnUs;
    }
}

Lang ResolveLanguage(std::string_view setting) {
    const std::string norm = NormalizeLanguageSetting(setting);
    if (norm == "auto") return DetectSystemLanguage();
    Lang parsed = Lang::ZhCn;
    if (TryParseLocaleTag(norm, parsed)) return parsed;
    return Lang::EnUs;
}

const char* LanguageCode(Lang lang) {
    const size_t idx = static_cast<size_t>(lang);
    return idx < kLangCount ? kLangEntries[idx].code : "en-US";
}

const char* LanguageNativeName(Lang lang) {
    const size_t idx = static_cast<size_t>(lang);
    return idx < kLangCount ? kLangEntries[idx].native_name : "English";
}

std::string CycleLanguageSetting(std::string_view current, int delta) {
    const std::string norm = NormalizeLanguageSetting(current);
    int idx = 0;
    for (size_t i = 0; i < kCycleOrder.size(); ++i) {
        if (norm == kCycleOrder[i]) {
            idx = static_cast<int>(i);
            break;
        }
    }
    const int n = static_cast<int>(kCycleOrder.size());
    const int next = ((idx + delta) % n + n) % n;
    return kCycleOrder[static_cast<size_t>(next)];
}

std::string LanguageSettingDisplay(std::string_view setting, Lang active_lang) {
    const std::string norm = NormalizeLanguageSetting(setting);
    if (norm == "auto") {
        return std::string(Tr(active_lang, StrId::LangAutoPrefix)) + " (" + LanguageNativeName(active_lang) + ")";
    }
    return LanguageNativeName(ResolveLanguage(norm));
}

std::wstring ChooseUiFontFamily(Lang lang) {
    const wchar_t* const* candidates = nullptr;
    size_t candidate_count = 0;

    static const wchar_t* kZhCnFonts[] = {L"HarmonyOS Sans SC", L"Microsoft YaHei UI", L"Microsoft YaHei", L"Segoe UI"};
    static const wchar_t* kZhTwFonts[] = {L"Microsoft JhengHei UI", L"Microsoft JhengHei", L"Microsoft YaHei UI", L"Segoe UI"};
    static const wchar_t* kJaFonts[] = {L"Yu Gothic UI", L"Meiryo UI", L"Meiryo", L"Microsoft YaHei UI", L"Segoe UI"};
    static const wchar_t* kKoFonts[] = {L"Malgun Gothic", L"Microsoft YaHei UI", L"Segoe UI"};
    static const wchar_t* kLatinFonts[] = {L"Segoe UI", L"Microsoft YaHei UI", L"Arial"};

    switch (lang) {
        case Lang::ZhCn: candidates = kZhCnFonts; candidate_count = 4; break;
        case Lang::ZhTw: candidates = kZhTwFonts; candidate_count = 4; break;
        case Lang::JaJp: candidates = kJaFonts; candidate_count = 5; break;
        case Lang::KoKr: candidates = kKoFonts; candidate_count = 3; break;
        default: candidates = kLatinFonts; candidate_count = 3; break;
    }

    Gdiplus::InstalledFontCollection installed;
    const INT count = installed.GetFamilyCount();
    if (count > 0) {
        std::unique_ptr<Gdiplus::FontFamily[]> families(new Gdiplus::FontFamily[static_cast<size_t>(count)]);
        INT found = 0;
        installed.GetFamilies(count, families.get(), &found);
        for (size_t c = 0; c < candidate_count; ++c) {
            for (INT i = 0; i < found; ++i) {
                WCHAR name[LF_FACESIZE]{};
                families[i].GetFamilyName(name);
                if (wcscmp(name, candidates[c]) == 0) return candidates[c];
            }
        }
    }
    return candidates[candidate_count - 1];
}

const char* Tr(Lang lang, StrId id) {
    const size_t li = static_cast<size_t>(lang);
    const size_t si = static_cast<size_t>(id);
    if (li >= kLangCount || si >= kStrCount) return "";
    const char* value = (*kTables[li])[si];
    return value != nullptr ? value : "";
}

std::wstring TrW(Lang lang, StrId id) {
    return util::Utf8ToWide(Tr(lang, id));
}

namespace {

std::string ReplaceToken(std::string text, std::string_view token, std::string_view value) {
    size_t pos = 0;
    while ((pos = text.find(token, pos)) != std::string::npos) {
        text.replace(pos, token.size(), value);
        pos += value.size();
    }
    return text;
}

}  // namespace

std::string Format(Lang lang, StrId id, std::string_view arg0) {
    return ReplaceToken(Tr(lang, id), "{0}", arg0);
}

std::string Format(Lang lang, StrId id, std::string_view arg0, std::string_view arg1) {
    std::string out = ReplaceToken(Tr(lang, id), "{0}", arg0);
    return ReplaceToken(std::move(out), "{1}", arg1);
}

std::wstring FormatW(Lang lang, StrId id, const std::wstring& arg0) {
    return util::Utf8ToWide(Format(lang, id, util::WideToUtf8(arg0)));
}

}  // namespace spindle::overlay::i18n
