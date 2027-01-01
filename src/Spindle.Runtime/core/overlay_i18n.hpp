#ifndef SPINDLE_OVERLAY_I18N_HPP
#define SPINDLE_OVERLAY_I18N_HPP

#include <string>
#include <string_view>

namespace spindle::overlay::i18n {

enum class Lang {
    ZhCn = 0,
    ZhTw,
    EnUs,
    JaJp,
    KoKr,
    FrFr,
    DeDe,
    EsEs,
    RuRu,
    Count
};

enum class StrId {
    StateOn = 0,
    StateOff,
    HintBool,
    HintKey,
    HintString,
    LoaderTitle,
    LoaderDesc,
    LoaderScaleLabel,
    LoaderScaleHint,
    LoaderToggleLabel,
    LoaderToggleHint,
    LoaderHideUidLabel,
    LoaderHideUidHint,
    LoaderLangLabel,
    LoaderLangHint,
    LoaderSub,
    LoaderContext,
    LangAutoPrefix,
    ToastWriteFailTitle,
    ToastWriteFailFile,
    ToastWriteLoaderFail,
    ToastSavedScale,
    ToastSavedToggle,
    ToastSavedField,
    ToastEnabledField,
    ToastDisabledField,
    ToastSavedKey,
    ToastUidHideOn,
    ToastUidHideOff,
    ToastSavedLang,
    ToastModeHold,
    ToastModeToggle,
    ToastBindCancelled,
    ToastBindNormalKey,
    ToastBindPressNew,
    ToastBindResetDefault,
    ToastEditNumberHint,
    ToastEditValidNumber,
    ToastEditUnchanged,
    ToastEditInvalidRestored,
    ToastEditCancelled,
    ToastEditClearedText,
    ToastEditClearedNumber,
    ToastTabCycle,
    ToastFallbackActive,
    HeaderOpenClose,
    HeaderFallback,
    KeyRebind,
    KeyPressNew,
    StatTargetFps,
    StatPresentFps,
    StatFov,
    StatD3dPresent,
    StatFovSub,
    StatLoadedMods,
    StatResolution,
    StatBackbuffer,
    StatSharedUi,
    NoteFps1,
    NoteFps2,
    NoteFps3,
    NoteLoader1,
    NoteLoader2,
    NoteLoader3,
    NoteFreecam1,
    NoteFreecam2,
    FooterDefault,
    FooterEditing,
    FooterBinding,
    FooterTabSwitch,
    FooterClose,
    IndicatorLead,
    IndicatorOpenMenu,
    IndicatorFallback,
    Count
};

std::string NormalizeLanguageSetting(std::string_view raw);
Lang DetectSystemLanguage();
Lang ResolveLanguage(std::string_view setting);
const char* LanguageCode(Lang lang);
const char* LanguageNativeName(Lang lang);
std::string CycleLanguageSetting(std::string_view current, int delta);
std::string LanguageSettingDisplay(std::string_view setting, Lang active_lang);
std::wstring ChooseUiFontFamily(Lang lang);

const char* Tr(Lang lang, StrId id);
std::wstring TrW(Lang lang, StrId id);

std::string Format(Lang lang, StrId id, std::string_view arg0);
std::string Format(Lang lang, StrId id, std::string_view arg0, std::string_view arg1);
std::wstring FormatW(Lang lang, StrId id, const std::wstring& arg0);

}  // namespace spindle::overlay::i18n

#endif  // SPINDLE_OVERLAY_I18N_HPP
