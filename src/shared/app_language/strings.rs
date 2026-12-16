//! THE string table: every word Settings and onboarding show, in English
//! (the source) and Arabic. One entry per string:
//!
//!     key: "English"
//!         | "Arabic";
//!
//! To correct a wording, change its text here (nothing else). `{}` is a value
//! filled in at run time (`app_language::fmt`). Keep the keys: code names them.
//! Arabic: Modern Standard Arabic, Western digits, product and technical names
//! in Latin (ARABIC_UI_SPEC.md §6). Seeded from the approved design table
//! (ARABIC_STRINGS.md, 2026-11-11).

/// Builds `S` (one key per entry) and the table (`[English, Arabic]` per
/// key; every Arabic string led by a right-to-left mark).
macro_rules! strings {
    ($($key:ident: $en:literal | $ar:literal;)*) => {
        /// A string of the table (`app_language::tr`).
        #[allow(non_camel_case_types)]
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        #[repr(u16)]
        pub enum S { $($key),* }

        pub(super) const TABLE: &[[&str; 2]] = &[$([$en, concat!("\u{200F}", $ar)]),*];

        /// Every key's name, in table order (the tests).
        #[cfg(test)]
        pub(super) const KEYS: &[&str] = &[$(stringify!($key)),*];
    };
}

strings! {
    win_search_ph: "Search settings"
        | "ابحث في الإعدادات";
    win_search_none: "Nothing found"
        | "لا نتائج";
    win_search_keys: "Enter opens · ↑↓ move · Esc closes"
        | "Enter للفتح · ↑↓ للتنقل · Esc للإغلاق";
    win_title: "OpenCircle Settings"
        | "إعدادات OpenCircle";
    win_pill_one: "1 problem to fix before saving"
        | "مشكلة واحدة يجب إصلاحها قبل الحفظ";
    win_pill_two: "2 problems to fix before saving"
        | "مشكلتان يجب إصلاحهما قبل الحفظ";
    nav_general: "General"
        | "عام";
    nav_appearance: "Appearance"
        | "المظهر";
    nav_look: "Circle to Search"
        | "البحث بالدائرة";
    nav_ai: "Ask AI"
        | "اسأل الذكاء الاصطناعي";
    nav_text: "Text reading"
        | "قراءة النص";
    nav_translate: "Translate"
        | "الترجمة";
    nav_snip: "Snip"
        | "لقطة الشاشة";
    nav_history: "History"
        | "السجل";
    nav_shortcuts: "Shortcuts"
        | "الاختصارات";
    nav_privacy: "Privacy & data"
        | "الخصوصية والبيانات";
    nav_about: "About"
        | "حول";
    nav_labs: "Labs"
        | "ميزات تجريبية";
    nav_exp: "Exp"
        | "تجريبي";
    c_off: "Off"
        | "إيقاف";
    c_on: "On"
        | "تشغيل";
    c_browse: "Browse…"
        | "استعراض…";
    c_reset: "Reset"
        | "إعادة تعيين";
    c_open_history: "Open History"
        | "فتح السجل";
    c_play_preview: "Play preview"
        | "تشغيل المعاينة";
    c_preview: "Preview"
        | "معاينة";
    c_prev_preview: "Previous preview"
        | "المعاينة السابقة";
    c_next_preview: "Next preview"
        | "المعاينة التالية";
    c_not_set: "Not set"
        | "غير معيّن";
    c_press_keys: "Press keys…"
        | "اضغط المفاتيح…";
    g_lang: "App language"
        | "لغة التطبيق";
    g_lang_desc: "The language of OpenCircle’s windows and menus. Your language is the one you picked in setup"
        | "لغة نوافذ OpenCircle وقوائمه. «لغتك» هي التي اخترتها عند الإعداد";
    g_widget_size: "Widget size"
        | "حجم الأدوات";
    g_size_s: "S"
        | "S";
    g_size_m: "M"
        | "M";
    g_size_l: "L"
        | "L";
    g_size_xl: "XL"
        | "XL";
    g_widget_size_d: "How big the floating bars, toolbars and cards are"
        | "حجم الأشرطة وأدوات الالتقاط والبطاقات العائمة";
    // the App language list: "your language" names the language it is now,
    // then each UI language in its own name (`Lang::endonym`: lang_en, lang_ar)
    g_lang_yours: "Your language ({})"
        | "لغتك ({})";
    g_default: "Default action"
        | "الإجراء الافتراضي";
    g_default_desc: "What Enter does after you select something"
        | "ما يفعله Enter بعد أن تحدد شيئًا";
    g_default_search: "Search"
        | "بحث";
    g_default_ai: "Ask AI"
        | "الذكاء الاصطناعي";
    g_default_text: "Copy text"
        | "نسخ النص";
    g_default_copy: "Copy image"
        | "نسخ الصورة";
    g_start_win: "Start OpenCircle when Windows starts"
        | "تشغيل OpenCircle عند بدء Windows";
    g_start_linux: "Start OpenCircle when you log in"
        | "تشغيل OpenCircle عند تسجيل الدخول";
    g_start_desc: "OpenCircle waits in the tray, with no window"
        | "ينتظر OpenCircle في علبة النظام دون أي نافذة";
    g_folder: "Save folder"
        | "مجلد الحفظ";
    g_folder_tip_browse: "Choose the save folder"
        | "اختيار مجلد الحفظ";
    g_update: "Keep OpenCircle up to date"
        | "إبقاء OpenCircle محدّثًا";
    g_update_desc: "Downloads new versions in the background; they install when OpenCircle restarts. Sends only the version request: nothing about you or your screen"
        | "ينزّل الإصدارات الجديدة في الخلفية، وتُثبَّت عند إعادة تشغيل OpenCircle. لا يُرسل سوى طلب الإصدار: لا شيء عنك أو عن شاشتك";
    g_updates_check: "Check now"
        | "التحقق الآن";
    a_reduce: "Reduce animations"
        | "تقليل الحركة";
    a_reduce_off: "Off"
        | "متوقف";
    a_themes: "App and widget themes (12 palettes)"
        | "سمات التطبيق والأدوات (12 لوحة ألوان)";
    a_themes_desc: "The Settings window and every floating widget; a light card turns light mode on"
        | "نافذة الإعدادات وكل أداة عائمة؛ البطاقة الفاتحة تفعّل الوضع الفاتح";
    th_sapphire: "Sapphire"
        | "الياقوت";
    th_sapphire_d: "Deep cobalt blue"
        | "أزرق كوبالتي عميق";
    th_obsidian: "Obsidian"
        | "السَّبَج";
    th_obsidian_d: "Smoked dark charcoal"
        | "فحمي داكن مدخّن";
    th_mica: "Mica Slate"
        | "الأردواز";
    th_mica_d: "Cool slate grey"
        | "رمادي أردوازي بارد";
    th_titanium: "Titanium"
        | "التيتانيوم";
    th_titanium_d: "Warm brushed gunmetal"
        | "معدني مصقول دافئ";
    th_amethyst: "Amethyst"
        | "الجَمَشت";
    th_amethyst_d: "Velvet iris & violet"
        | "بنفسجي مخملي";
    th_emerald: "Emerald"
        | "الزمرّد";
    th_emerald_d: "Deep forest jade"
        | "أخضر يشمي عميق";
    th_rose: "Rose Quartz"
        | "الكوارتز الوردي";
    th_rose_d: "Warm dusk crimson"
        | "قرمزي كالغسق";
    th_graphite: "Graphite"
        | "الجرافيت";
    th_graphite_d: "Calm neutral carbon"
        | "كربوني محايد هادئ";
    th_midnight: "Midnight OLED"
        | "منتصف الليل OLED";
    th_midnight_d: "Pitch-black high contrast"
        | "أسود حالك بتباين عالٍ";
    th_frost: "Arctic Frost"
        | "الصقيع القطبي";
    th_frost_d: "Pale icy blue"
        | "أزرق جليدي فاتح";
    th_daylight: "Daylight"
        | "ضوء النهار";
    th_daylight_d: "Crisp alabaster light"
        | "فاتح مرمري ناصع";
    th_sandstone: "Sandstone"
        | "الحجر الرملي";
    th_sandstone_d: "Warm paper & dune ivory"
        | "عاجي دافئ كالورق";
    a_looks: "Active look screen borders"
        | "حواف الشاشة أثناء العمل";
    a_looks_desc: "The screen edge and the accent while OpenCircle is open"
        | "حافة الشاشة ولون التمييز أثناء فتح OpenCircle";
    lk_glow: "Sapphire Glow"
        | "توهّج الياقوت";
    lk_glow_d: "Sapphire blue to indigo glow round the screen"
        | "توهّج من الأزرق الياقوتي إلى النيلي حول الشاشة";
    lk_glow_b: "Default"
        | "افتراضي";
    lk_spectrum: "Spectrum"
        | "الطيف";
    lk_spectrum_d: "Multi-colour rainbow glow"
        | "توهّج بألوان قوس قزح";
    lk_spectrum_b: "Vivid"
        | "زاهٍ";
    lk_aurora: "Aurora Borealis"
        | "الشفق القطبي";
    lk_aurora_d: "Northern emerald, teal & violet ribbon"
        | "شريط زمردي وفيروزي وبنفسجي";
    lk_aurora_b: "New"
        | "جديد";
    lk_horizon: "Horizon Pulse"
        | "نبض الأفق";
    lk_horizon_d: "Soft light along the top & bottom"
        | "ضوء ناعم على الحافتين العليا والسفلى";
    lk_horizon_b: "Calm"
        | "هادئ";
    lk_sunset: "Sunset Flare"
        | "وهج الغروب";
    lk_sunset_d: "Warm amber, coral & magenta horizon"
        | "أفق كهرماني ومرجاني وأرجواني دافئ";
    lk_sunset_b: "Warm"
        | "دافئ";
    lk_ocean: "Ocean Ripple"
        | "تموّج المحيط";
    lk_ocean_d: "Bioluminescent aqua & deep azure"
        | "أزرق مائي متلألئ ولازوردي عميق";
    lk_ocean_b: "Cool"
        | "بارد";
    lk_neon: "Cyber Neon"
        | "نيون رقمي";
    lk_neon_d: "High-energy electric cyan & hot pink"
        | "سماوي كهربائي ووردي متّقد";
    lk_neon_b: "Vibrant"
        | "نابض";
    lk_solar: "Solar Gold"
        | "الذهب الشمسي";
    lk_solar_d: "Champagne gold & warm white lustre"
        | "ذهبي شمباني بلمعان أبيض دافئ";
    lk_solar_b: "Luxury"
        | "فاخر";
    lk_hud: "Optical HUD"
        | "محدِّد التصويب";
    lk_hud_d: "Precision viewfinder corner brackets"
        | "أقواس زوايا دقيقة كعدسة الكاميرا";
    lk_hud_b: "Minimal"
        | "بسيط";
    lk_custom: "Custom"
        | "مخصّص";
    cu_colours: "Colours"
        | "الألوان";
    cu_colours_desc: "The screen edge, selection and buttons"
        | "حافة الشاشة والتحديد والأزرار";
    cu_colours_two: "Two colours of my own"
        | "لونان من اختياري";
    cu_two: "Your two colours"
        | "لوناك";
    cu_two_desc: "From the top-left corner round to the opposite one"
        | "من الزاوية العليا اليسرى حتى الزاوية المقابلة";
    cu_glow: "Glow strength"
        | "شدّة التوهّج";
    cu_glow_desc: "How bright the edge glow is"
        | "مدى سطوع توهّج الحافة";
    cu_dim: "Dim"
        | "التعتيم";
    cu_dim_desc: "How much the frozen screen darkens"
        | "مقدار إعتام الشاشة المجمّدة";
    cu_corners: "Selection corners"
        | "زوايا التحديد";
    cu_corners_desc: "The brackets on a snapped box"
        | "الأقواس على المربع الملتقط";
    cu_white: "White"
        | "أبيض";
    cu_accent: "Accent"
        | "لون التمييز";
    cu_style: "Corner style"
        | "شكل الزوايا";
    cu_style_desc: "Four corners, or a frame all round"
        | "أربع زوايا، أو إطار كامل";
    cu_corners_opt: "Corners"
        | "زوايا";
    cu_frame: "Frame"
        | "إطار";
    cu_edge_for: "Screen edge for"
        | "حافة الشاشة في";
    cu_edge_for_desc: "Each mode has its own edge"
        | "لكل وضع حافته";
    cu_circle: "Circle"
        | "الدائرة";
    cu_snip: "Snip"
        | "اللقطة";
    cu_edge: "Edge style"
        | "نمط الحافة";
    cu_edge_desc: "A soft glow along the screen edge, or none"
        | "توهّج ناعم على حافة الشاشة، أو بدونه";
    cu_glow_opt: "Glow"
        | "توهّج";
    cu_none: "None"
        | "بلا";
    l_hero: "Circle to Search"
        | "البحث بالدائرة";
    l_hero_desc: "Circle anything and search in your browser."
        | "أحِط أي شيء بدائرة وابحث عنه في متصفحك.";
    l_sel: "Selection"
        | "التحديد";
    l_sel_desc: "Snap: a rounded box with corners to drag"
        | "الالتقاط: مربع مستدير الزوايا تسحب أركانه";
    l_sel_snap: "Snap to box"
        | "التقاط إلى مربع";
    l_sel_drawn: "As drawn"
        | "كما رُسم";
    l_themes: "Themes and screen borders"
        | "السمات وحواف الشاشة";
    l_themes_desc: "All 12 themes and the screen border looks live in Appearance"
        | "السمات الاثنتا عشرة وأشكال حواف الشاشة كلها في «المظهر»";
    ai_hero_desc: "Ask a question about what is on your screen."
        | "اطرح سؤالًا عمّا تعرضه شاشتك.";
    ai_from: "Answers from"
        | "مصدر الإجابات";
    ai_from_browser: "Google AI Mode in your browser. No key"
        | "Google AI Mode في متصفحك، دون مفتاح";
    ai_from_desc: "Who answers your questions"
        | "من يجيب عن أسئلتك";
    ai_browser: "Browser"
        | "المتصفح";
    ai_provider: "AI provider"
        | "مزوّد ذكاء اصطناعي";
    ai_prov: "Provider"
        | "المزوّد";
    ai_prov_desc: "The service that answers, with your key"
        | "الخدمة التي تجيب، بمفتاحك";
    ai_prov_choose: "Choose a provider"
        | "اختر مزوّدًا";
    ai_url: "Server URL"
        | "عنوان الخادم";
    ai_url_desc: "Your own server or any compatible API"
        | "خادمك الخاص أو أي واجهة API متوافقة";
    ai_url_ph: "https://my-server.example/v1"
        | "https://my-server.example/v1";
    ai_model: "Model"
        | "النموذج";
    ai_model_desc: "The model id sent to the provider"
        | "معرّف النموذج الذي يُرسَل إلى المزوّد";
    ai_model_eg: "e.g. {}"
        | "مثل {}";
    ai_key: "API key"
        | "مفتاح API";
    ai_key_desc: "Kept in your system keyring, never in a file"
        | "يُحفظ في مخزن مفاتيح النظام، ولا يُكتب في ملف أبدًا";
    ai_key_local: "Not needed for a server on this PC"
        | "غير مطلوب لخادم على هذا الجهاز";
    ai_key_ph: "Paste your API key"
        | "الصق مفتاح API";
    ai_key_save: "Save key"
        | "حفظ المفتاح";
    ai_key_replace: "Replace"
        | "استبدال";
    ai_key_remove: "Remove"
        | "إزالة";
    ai_stays: "AI chat stays open"
        | "إبقاء محادثة الذكاء الاصطناعي مفتوحة";
    ai_stays_desc: "Keep the chat above other apps. Its pin unpins and closes it"
        | "تبقى المحادثة فوق التطبيقات الأخرى، ودبّوسها يلغي التثبيت ويغلقها";
    ai_stays_follow: "After a follow-up"
        | "بعد سؤال متابعة";
    ai_stays_always: "Always"
        | "دائمًا";
    ai_zoom: "Chat text size"
        | "حجم نص المحادثة";
    ai_zoom_desc: "Also Ctrl+= larger, Ctrl+- smaller, Ctrl+0 back to 100 % in the chat"
        | "أو Ctrl+= للتكبير وCtrl+- للتصغير وCtrl+0 للعودة إلى 100 % داخل المحادثة";
    ai_web: "Web search"
        | "البحث في الويب";
    ai_web_desc: "The AI can search DuckDuckGo and Wikipedia for recent facts. Only the search words are sent, never your screen"
        | "يمكن للذكاء الاصطناعي البحث في DuckDuckGo وWikipedia عن أحدث المعلومات. تُرسل كلمات البحث فقط، ولا تُرسل شاشتك أبدًا";
    ai_hist: "Chat history"
        | "سجل المحادثات";
    ai_hist_on: "On: chats, text only, kept on this PC. Kept and cleared in History"
        | "مفعّل: المحادثات نصًّا فقط، محفوظة على هذا الجهاز. تُدار وتُمسح من «السجل»";
    t_hero_desc: "Select screen text and copy it into any app."
        | "حدّد نص الشاشة وانسخه إلى أي تطبيق.";
    t_engine: "Engine"
        | "المحرّك";
    t_auto: "Auto"
        | "تلقائي";
    t_fast: "Fast"
        | "سريع";
    t_accurate: "Accurate"
        | "دقيق";
    t_add: "Add in Windows"
        | "إضافة في Windows";
    tr_hero_desc: "Read your screen in your language, in place."
        | "اقرأ شاشتك بلغتك، في مكانها.";
    tr_engine: "Engine"
        | "المحرّك";
    tr_engine_local: "The fastest; no key, nothing leaves your PC; more literal than AI"
        | "الأسرع؛ بلا مفتاح، ولا يغادر جهازك شيء؛ أكثر حرفية من الذكاء الاصطناعي";
    tr_ai: "AI"
        | "الذكاء الاصطناعي";
    tr_local: "Local"
        | "محلي";
    tr_online: "Online"
        | "عبر الإنترنت";
    tr_engine_online: "Google Translate, free, needs internet; only the text is sent"
        | "Google Translate، مجاني ويحتاج إلى الإنترنت؛ يُرسل النص فقط";
    tr_source: "Source language"
        | "لغة المصدر";
    tr_source_desc: "What the text on screen is in; picks the text recognizer"
        | "لغة النص على الشاشة؛ وبها يُختار قارئ النص";
    tr_detect: "Detect automatically"
        | "اكتشاف تلقائي";
    tr_target: "Target language"
        | "اللغة الهدف";
    tr_target_desc: "What the text is translated into"
        | "اللغة التي يُترجم إليها النص";
    lang_ar: "Arabic"
        | "العربية";
    lang_en: "English"
        | "الإنجليزية";
    lang_fr: "French"
        | "الفرنسية";
    lang_de: "German"
        | "الألمانية";
    lang_es: "Spanish"
        | "الإسبانية";
    lang_pt: "Portuguese"
        | "البرتغالية";
    lang_it: "Italian"
        | "الإيطالية";
    lang_nl: "Dutch"
        | "الهولندية";
    lang_ru: "Russian"
        | "الروسية";
    lang_uk: "Ukrainian"
        | "الأوكرانية";
    lang_pl: "Polish"
        | "البولندية";
    lang_tr: "Turkish"
        | "التركية";
    lang_fa: "Persian"
        | "الفارسية";
    lang_ur: "Urdu"
        | "الأردية";
    lang_he: "Hebrew"
        | "العبرية";
    lang_hi: "Hindi"
        | "الهندية";
    lang_id: "Indonesian"
        | "الإندونيسية";
    lang_vi: "Vietnamese"
        | "الفيتنامية";
    lang_th: "Thai"
        | "التايلاندية";
    lang_ja: "Japanese"
        | "اليابانية";
    lang_ko: "Korean"
        | "الكورية";
    lang_pt_br: "Portuguese (Brazil)"
        | "البرتغالية (البرازيل)";
    lang_zh_hant: "Chinese (Traditional)"
        | "الصينية (التقليدية)";
    lang_zh: "Chinese (Simplified)"
        | "الصينية (المبسّطة)";
    s_hero_desc: "Take pictures, record video and audio."
        | "التقط صورًا وسجّل فيديو وصوتًا.";
    s_row_desc: "Click a window or drag an area"
        | "انقر نافذة أو اسحب لتحديد منطقة";
    s_copy: "Copy when picked"
        | "النسخ عند التحديد";
    s_copy_desc: "The picked area is also copied, ready to paste into an AI chat"
        | "تُنسخ المنطقة المحددة أيضًا، جاهزة للصق في محادثة ذكاء اصطناعي";
    s_size: "Picture size"
        | "حجم الصورة";
    s_size_desc: "Long edge for Copy and Save; AI chats shrink bigger ones anyway"
        | "الضلع الأطول عند النسخ والحفظ؛ محادثات الذكاء الاصطناعي تصغّر الأكبر منه على أي حال";
    s_original: "Original"
        | "الأصلي";
    s_as: "Save as"
        | "الحفظ بصيغة";
    s_as_desc: "The file Save writes"
        | "نوع الملف الذي يكتبه الحفظ";
    s_png: "PNG"
        | "PNG";
    s_jpeg: "JPEG"
        | "JPEG";
    s_pointer: "Mouse pointer"
        | "مؤشر الماوس";
    s_pointer_desc: "Draw the pointer into the capture"
        | "رسم المؤشر في اللقطة";
    s_timer: "Timer"
        | "المؤقّت";
    s_timer_desc: "Wait before a snip captures, so you can open a menu first"
        | "الانتظار قبل الالتقاط، لتتمكن من فتح قائمة أولًا";
    s_t3: "3 s"
        | "3 ث";
    s_t5: "5 s"
        | "5 ث";
    s_t10: "10 s"
        | "10 ث";
    s_long: "Long capture"
        | "اللقطة الطويلة";
    s_long_desc: "How tall a long capture may grow; taller takes more memory"
        | "أقصى طول للقطة الطويلة بالبكسل؛ الأطول يستهلك ذاكرة أكثر";
    s_px5: "5,000 px"
        | "5,000";
    s_px10: "10,000 px"
        | "10,000";
    s_px20: "20,000 px"
        | "20,000";
    s_recent: "Recent captures"
        | "اللقطات الأخيرة";
    s_recent_on: "On: the last 20, on this PC only. Kept and cleared in History"
        | "مفعّل: آخر 20، على هذا الجهاز فقط. تُدار وتُمسح من «السجل»";
    h_captures_desc: "The last 20 snips, on this PC only. Off deletes them"
        | "آخر 20 لقطة، على هذا الجهاز فقط. الإيقاف يحذفها";
    h_chats_desc: "AI chats, text only, on this PC. Off deletes them"
        | "محادثات الذكاء الاصطناعي، نصًّا فقط، على هذا الجهاز. الإيقاف يحذفها";
    h_kept: "{} kept"
        | "المحفوظ: {}";
    h_kept_rec: "{} kept · {} recordings"
        | "المحفوظ: {} · التسجيلات: {}";
    h_kept_rec1: "{} kept · 1 recording"
        | "المحفوظ: {} · تسجيل واحد";
    h_recs: "{} recordings"
        | "التسجيلات: {}";
    h_rec1: "1 recording"
        | "تسجيل واحد";
    h_none: "Nothing kept"
        | "لا شيء محفوظ";
    h_clear: "Clear"
        | "مسح";
    h_all: "Clear all"
        | "مسح الكل";
    h_all_desc: "Every kept capture, recording and chat on this PC"
        | "كل اللقطات والتسجيلات والمحادثات المحفوظة على هذا الجهاز";
    h_all_btn: "Clear all…"
        | "مسح الكل…";
    k_note: "Click any box to record keys"
        | "انقر أي مربع لتسجيل المفاتيح";
    // added for reset shortcuts
    k_reset: "Reset shortcuts"
        | "إعادة ضبط الاختصارات";
    k_reset_desc: "Puts every shortcut back to its default"
        | "تعيد كل اختصار إلى قيمته الافتراضية";
    k_reset_same: "Every shortcut is already at its default"
        | "كل الاختصارات على قيمتها الافتراضية";
    k_reset_btn: "Reset to defaults"
        | "إعادة إلى الافتراضي";
    k_reset_ask: "Reset every shortcut to its default?"
        | "هل تريد إعادة كل اختصار إلى قيمته الافتراضية؟";
    k_reset_do: "Reset"
        | "إعادة الضبط";
    k_reset_done: "Shortcuts are back at their defaults"
        | "عادت الاختصارات إلى قيمتها الافتراضية";
    k_reset_undo: "Undo"
        | "تراجع";
    k_group_open: "Open"
        | "فتح";
    k_group_quick: "Quick actions"
        | "إجراءات سريعة";
    k_open: "Circle to Search"
        | "البحث بالدائرة";
    k_open_desc: "Freezes the screen so you can circle or select"
        | "يجمّد الشاشة لتحيط شيئًا بدائرة أو تحدده";
    k_whole: "Whole screen"
        | "الشاشة كاملة";
    k_explain: "Ask AI"
        | "اسأل الذكاء الاصطناعي";
    k_circle: "The area you circle"
        | "المنطقة التي تحيطها بدائرة";
    k_copytext: "Copy text"
        | "نسخ النص";
    k_lens: "Search in browser"
        | "بحث في المتصفح";
    k_colour: "Pick a colour"
        | "التقاط لون";
    k_colour_desc: "Click copies HEX, Shift+click RGB"
        | "النقر ينسخ HEX، وShift+نقر ينسخ RGB";
    k_ruler: "Measure the screen"
        | "قياس الشاشة";
    k_ruler_desc: "Drag to measure in pixels"
        | "اسحب للقياس بالبكسل";
    k_cancel: "Esc cancels · Delete clears"
        | "Esc للإلغاء · Delete للمسح";
    k_tip: "{} shortcut"
        | "اختصار {}";
    p_note: "Nothing leaves your PC until you choose an action. No telemetry or analytics."
        | "لا يغادر جهازك شيء حتى تختار إجراءً. لا قياس عن بُعد ولا تحليلات.";
    p_h1: "Feature"
        | "الميزة";
    p_h2: "What leaves your PC"
        | "ما يغادر جهازك";
    p_h3: "Where it goes"
        | "وجهته";
    p_r1a: "Search in browser"
        | "البحث في المتصفح";
    p_r1b: "The selected area, or only the text you selected"
        | "المنطقة المحددة، أو النص الذي حددته فقط";
    p_r1c: "Google Lens or Search, in your default browser"
        | "Google Lens أو بحث Google، في متصفحك الافتراضي";
    p_r2a: "Ask AI, no key"
        | "اسأل الذكاء الاصطناعي، بلا مفتاح";
    p_r2c: "Google AI Mode, in your default browser"
        | "Google AI Mode، في متصفحك الافتراضي";
    p_r3a: "Ask AI, your key"
        | "اسأل الذكاء الاصطناعي، بمفتاحك";
    p_r3b: "Your question and the selected area"
        | "سؤالك والمنطقة المحددة";
    p_r3c: "Your AI provider, or your own server"
        | "مزوّد الذكاء الاصطناعي لديك، أو خادمك الخاص";
    p_r4a: "Translate with AI"
        | "الترجمة بالذكاء الاصطناعي";
    p_r4b: "The text read from the screen"
        | "النص المقروء من الشاشة";
    p_r4c: "Your AI provider"
        | "مزوّد الذكاء الاصطناعي لديك";
    p_r5a: "Text reading (OCR)"
        | "قراءة النص (OCR)";
    p_nothing: "Nothing"
        | "لا شيء";
    p_here: "Runs on this PC"
        | "يعمل على هذا الجهاز";
    p_r6a: "Local translate"
        | "الترجمة المحلية";
    p_r7a: "Updates"
        | "التحديثات";
    p_r7b: "Only the request for the latest version (when on)"
        | "طلب أحدث إصدار فقط (عند التفعيل)";
    p_r7c: "GitHub Releases"
        | "GitHub Releases";
    ab_mit: "MIT"
        | "MIT";
    // About, one line under the name (owner, 2026-11-11: clean and minimal)
    ab_what: "Open-source Circle to Search for Windows and Linux."
        | "«البحث بالدائرة» مفتوح المصدر لـ Windows وLinux.";
    ab_github: "GitHub"
        | "GitHub";
    ab_website: "Website"
        | "الموقع";
    ab_licence: "MIT licence"
        | "رخصة MIT";
    // English: the bio of assets/about/profile.toml ({}); Arabic: the draft
    // (the owner corrects it). The name stays as the profile writes it.
    ab_dev_name: "Amer Alreyahi"
        | "عامر زهير الرياحي";
    ab_bio: "{}"
        | "مهندس حلول في الذكاء الاصطناعي وإدارة المحافظ والمشاريع";
    ab_profile: "GitHub profile"
        | "الملف على GitHub";
    ab_star: "Star OpenCircle"
        | "ضع نجمة لـ OpenCircle";
    ab_others: "Made by others"
        | "من صنع الآخرين";
    ab_others_desc: "Downloaded on first use, under their own licences"
        | "تُنزَّل عند أول استخدام، بتراخيصها الخاصة";
    ab_all: "All licences"
        | "كل التراخيص";
    ab_n1: "Text recognition"
        | "التعرّف على النص";
    ab_n2: "OCR ONNX export"
        | "تصدير OCR بصيغة ONNX";
    ab_n3: "ONNX Runtime"
        | "ONNX Runtime";
    ab_n4: "Local translation"
        | "الترجمة المحلية";
    ab_n4b: "OPUS-MT, Helsinki-NLP; ONNX by Xenova; lighter decoders: OptimaMT"
        | "OPUS-MT من Helsinki-NLP؛ وONNX من Xenova؛ والمفكّكات الأخف: OptimaMT";
    ab_n5b: "The iced contributors"
        | "المساهمون في iced";
    ab_n8: "Lucide icons"
        | "أيقونات Lucide";
    ab_n8b: "Lucide contributors"
        | "المساهمون في Lucide";
    ab_n9: "Inter font"
        | "خط Inter";
    ab_diag: "Copy diagnostics"
        | "نسخ التشخيص";
    ab_report: "Report a problem"
        | "الإبلاغ عن مشكلة";
    // added for About (owner, 2026-11-11, planning #177: clean and minimal)
    ab_trouble: "Something not working?"
        | "هل هناك ما لا يعمل؟";
    ab_trouble_desc: "Copies your version, OS, screens, a settings summary and recent log lines (no keys or folders). Nothing is sent until you paste it."
        | "ينسخ الإصدار والنظام والشاشات وملخص الإعدادات وآخر سطور السجل (دون مفاتيح أو مجلدات). لا يُرسَل شيء حتى تلصقه بنفسك.";
    ab_show_all: "Show all ({})"
        | "عرض الكل ({})";
    ab_show_fewer: "Show fewer"
        | "عرض أقل";
    ab_clip_credits: "Preview clip credits"
        | "حقوق مقاطع المعاينة";
    ab_credit_open: "Full credit on GitHub"
        | "الإشارة الكاملة على GitHub";
    ab_no_telemetry: "No telemetry. Nothing leaves this PC unless you choose an action."
        | "لا قياس عن بُعد. لا يغادر شيء هذا الجهاز إلا حين تختار إجراءً.";
    lb_note: "All off by default · Hidden when off"
        | "كلها متوقفة افتراضيًا · تختفي عند إيقافها";
    lb_tag: "Experimental"
        | "تجريبية";
    lb_song: "Song search"
        | "البحث عن أغنية";
    lb_song_d: "Find the song playing on your PC. Unfinished; may change"
        | "تعرّف على الأغنية التي تُشغَّل على جهازك. غير مكتملة؛ قد تتغير";
    lb_pins: "Pins"
        | "التثبيت الحيّ";
    lb_pins_d: "Keep a part of a window live above your windows. Unfinished; may change"
        | "أبقِ جزءًا من نافذة حيًّا فوق نوافذك. غير مكتملة؛ قد تتغير";
    lb_live: "Live translate"
        | "الترجمة الحيّة";
    lb_live_d: "Keep the screen translated as it changes. Unfinished; may change"
        | "أبقِ الشاشة مترجمة أثناء تغيّرها. غير مكتملة؛ قد تتغير";
    o_title: "Welcome to OpenCircle"
        | "مرحبًا بك في OpenCircle";
    // a step's number and name: the number isolated, so it reads first
    // (right) in Arabic, its dot after it (the design render showed ".5")
    o_step: "{}. {}"
        | "{}. {}";
    o_s_language: "Language"
        | "اللغة";
    o_s_welcome: "Welcome"
        | "الترحيب";
    g_folder_note: "Saving now uses one folder: {}"
        | "الحفظ يستخدم الآن مجلدًا واحدًا: {}";
    g_folder_note_d: "The Studio's own folder ({}) is no longer used."
        | "لم يعد مجلد الاستوديو الخاص ({}) مستخدمًا.";
    g_folder_note_ok: "Got it"
        | "حسنًا";
    g_welcome: "Welcome tour"
        | "جولة الترحيب";
    g_welcome_desc: "Replays the quick tour of your shortcuts"
        | "تعيد الجولة السريعة لاختصاراتك";
    g_welcome_again: "Show welcome again"
        | "عرض الترحيب مرة أخرى";
    gp_tips: "Tips"
        | "النصائح";
    g_tips_show: "Show tips"
        | "إظهار النصائح";
    g_tips_show_d: "A short hint the first time a feature is useful. Never while you are in a hurry."
        | "تلميح قصير في أول مرة تكون فيها الميزة مفيدة. لا يظهر أبدًا أثناء الاستعجال.";
    g_tips_what_d: "Every feature with its key. Also in the tray menu."
        | "كل ميزة مع اختصارها. موجودة أيضًا في قائمة الأيقونة.";
    g_tips_open: "Open"
        | "فتح";
    tip_got_it: "Got it"
        | "حسنًا";
    tip_dont_show: "Don’t show tips"
        | "عدم إظهار النصائح";
    tip_snip_a: "Hold"
        | "اضغط";
    tip_snip_b: "and drag to move a shape"
        | "واسحب لتحريك شكل";
    tip_orig_a: "Original"
        | "الأصلي";
    tip_orig_b: "shows the source text. Click again to go back."
        | "يعرض النص المصدر. انقر مرة أخرى للعودة.";
    tip_bar_a: "Type a question or circle anything. Press"
        | "اكتب سؤالاً أو ارسم دائرة حول أي شيء. اضغط";
    tip_bar_b: "to see what you can do."
        | "لمعرفة ما يمكنك فعله.";
    wc_title: "What can I do?"
        | "ماذا يمكنني أن أفعل؟";
    wc_circle: "Circle to Search"
        | "البحث بالدائرة";
    wc_circle_d: "Circle, drag or tap anything on screen to search it."
        | "ارسم دائرة أو اسحب أو انقر أي شيء على الشاشة للبحث عنه.";
    wc_translate: "Translate"
        | "الترجمة";
    wc_translate_d: "Replace the text on screen with your language."
        | "استبدل النص على الشاشة بلغتك.";
    wc_ai: "Ask AI"
        | "اسأل الذكاء الاصطناعي";
    wc_ai_d: "Ask about exactly what you circled."
        | "اسأل عن ما أحطته بدائرة بالضبط.";
    wc_text: "Copy text"
        | "نسخ النص";
    wc_text_d: "Copy the words from any picture or video."
        | "انسخ الكلمات من أي صورة أو فيديو.";
    wc_snip: "Snip"
        | "لقطة الشاشة";
    wc_snip_d: "Capture, mark up, copy or save in seconds."
        | "التقط وعلّق وانسخ أو احفظ في ثوانٍ.";
    wc_record: "Record"
        | "تسجيل";
    wc_record_d: "Video or audio. Audio alone: Alt+Shift+M."
        | "فيديو أو صوت. للصوت فقط: Alt+Shift+M.";
    wc_footer: "Open this any time"
        | "افتح هذه النافذة في أي وقت";
    wc_tray: "tray menu"
        | "قائمة الأيقونة";
    o_s_try: "Try it"
        | "جرّبها";
    o_try_title: "Try your shortcuts"
        | "جرّب اختصاراتك";
    o_try_desc: "These are your shortcuts. Press each one to tick it off; nothing is sent and nothing opens. You can change them any time in Settings > Shortcuts."
        | "هذه اختصاراتك. اضغط كل واحد لتعليمه؛ لا يُرسل شيء ولا يُفتح شيء. يمكنك تغييرها في أي وقت من الإعدادات > الاختصارات.";
    o_try_circle_d: "Freezes the screen so you can circle or select"
        | "يجمّد الشاشة لتحيط بدائرة أو تحدّد";
    o_try_snip_d: "Click a window or drag an area"
        | "انقر نافذة أو اسحب منطقة";
    o_try_translate_d: "The whole screen"
        | "الشاشة كاملة";
    o_tried: "Tried"
        | "جُرّب";
    o_try_press: "Press it to try"
        | "اضغطه لتجرّبه";
    o_s_ai: "Connect AI"
        | "ربط الذكاء الاصطناعي";
    o_s_look: "Look"
        | "المظهر";
    o_s_done: "Done"
        | "الانتهاء";
    o_s_shots: "Screenshots"
        | "لقطات الشاشة";

    o_skip: "Skip"
        | "تخطٍّ";
    o_finish: "Finish"
        | "إنهاء";
    o_lang: "Your language"
        | "لغتك";
    // (the app speaks only English and Arabic: "and uses it for the app" is
    // said only where it is true, so the English line stays as it was)
    o_lang_desc: "OpenCircle translates text on your screen into it. You can change it any time in Settings > Translate."
        | "يترجم OpenCircle النص على شاشتك إليها. يمكنك تغييرها متى شئت في الإعدادات، صفحة «الترجمة».";
    o_model_en: "Text in another language is translated into English with that language's local model, downloaded the first time you translate it. Nothing is downloaded or sent before that."
        | "يُترجَم النص المكتوب بلغة أخرى إلى الإنجليزية بنموذج تلك اللغة المحلي، ويُنزَّل أول مرة تترجمها. لا يُنزَّل أو يُرسَل شيء قبل ذلك.";
    o_model_pair: "{} → {} local translation"
        | "نموذج الترجمة المحلية من {} إلى {}";
    o_model_dl: "Your first translation downloads {} (about {} MB). Nothing is downloaded or sent before that."
        | "أول ترجمة تنزّل {} (نحو {} ميغابايت). لا يُنزَّل أو يُرسَل شيء قبل ذلك.";
    o_model_here: "{} is already on this PC."
        | "{} موجود على هذا الجهاز.";
    o_model_into: "Your first translation into {} downloads its local model. Nothing is downloaded or sent before that."
        | "أول ترجمة إلى {} تنزّل نموذجها المحلي. لا يُنزَّل أو يُرسَل شيء قبل ذلك.";
    o_model_none: "No local model translates into {} yet: choose AI in Settings > Translate to translate into it."
        | "لا يوجد بعد نموذج محلي يترجم إلى {}: اختر الذكاء الاصطناعي في الإعدادات، صفحة «الترجمة»، للترجمة إليها.";

    o_welcome_desc: "Press a shortcut, circle anything on your screen, then choose whether to search in your browser, ask AI, copy text or translate."
        | "اضغط اختصارًا، وأحِط أي شيء على شاشتك بدائرة، ثم اختر: البحث في متصفحك، أو سؤال الذكاء الاصطناعي، أو نسخ النص، أو الترجمة.";
    o_shots: "Allow screenshots"
        | "السماح بلقطات الشاشة";
    o_shots_desc: "Your desktop asks once whether OpenCircle may capture the screen, and only while an OpenCircle window is in front. Click Allow, then Share (or Allow) in its dialog."
        | "يسألك سطح المكتب مرة واحدة إن كان OpenCircle يستطيع التقاط الشاشة، وذلك فقط حين تكون إحدى نوافذه في المقدمة. انقر «سماح»، ثم «مشاركة» (أو «سماح») في مربع الحوار الذي يظهر.";
    o_allow: "Allow"
        | "سماح";
    o_allow_tip: "Ask the desktop for screenshot permission"
        | "طلب إذن لقطات الشاشة من سطح المكتب";
    o_once: "You are asked once; nothing is saved."
        | "يُطلب منك ذلك مرة واحدة؛ ولا يُحفظ شيء.";
    o_done_desc: "Ready whenever you need to search, read, translate or ask about your screen"
        | "جاهز متى احتجت إلى البحث أو القراءة أو الترجمة أو السؤال عن شاشتك";
    // ---------- added with the build (not in the design table: owner's check) ----------
    win_pill_few: "{} problems to fix before saving"
        | "{} مشكلات يجب إصلاحها قبل الحفظ";
    win_pill_many: "{} problems to fix before saving"
        | "{} مشكلة يجب إصلاحها قبل الحفظ";
    win_ask_close: "Save your changes before closing?"
        | "هل تحفظ تغييراتك قبل الإغلاق؟";
    win_discard: "Discard"
        | "تجاهل";
    trim_discard_ask: "Discard the trim?"
        | "تجاهل القص؟";
    win_keep_editing: "Keep editing"
        | "متابعة التعديل";
    win_save: "Save"
        | "حفظ";
    p_song_a: "Song search (Labs)"
        | "البحث عن الأغاني (ميزة تجريبية)";
    p_song_b: "A ~10-second clip, only when you press the music button"
        | "مقطع مدته 10 ثوانٍ تقريبًا، فقط عندما تضغط زر الموسيقى";
    p_song_c: "AudD (with your token)"
        | "AudD (برمزك الخاص)";
    p_web_a: "Ask AI web search"
        | "بحث الويب في «اسأل الذكاء الاصطناعي»";
    p_web_b: "Only the search words the AI picks (never your screen), and the pages it opens"
        | "كلمات البحث التي يختارها الذكاء الاصطناعي فقط (لا شاشتك أبدًا)، والصفحات التي يفتحها";
    p_web_c: "DuckDuckGo, then Wikipedia; the result pages' own sites"
        | "DuckDuckGo ثم Wikipedia؛ ومواقع صفحات النتائج نفسها";
    p_online_a: "Online translation"
        | "الترجمة عبر الإنترنت";
    p_online_b: "The text read from the screen (never the image), only when Online is the engine"
        | "النص المقروء من الشاشة (لا الصورة أبدًا)، فقط عندما يكون «عبر الإنترنت» هو المحرّك";
    p_online_c: "Google (its free web translator)"
        | "Google (مترجمه المجاني على الويب)";
    o_back_arrow: "← Back"
        | "→ رجوع";
    o_next_arrow: "Next →"
        | "التالي ←";
    o_fix_first: "Fix this first: {}"
        | "أصلح هذا أولًا: {}";
    o_save_failed: "Could not save your settings: {}"
        | "تعذّر حفظ إعداداتك: {}";
    lb_song_hero: "Name a song playing on your PC or microphone."
        | "تعرّف على أغنية تُشغَّل على جهازك أو يلتقطها الميكروفون.";
    c_preview_failed: "Couldn't download the preview. Check your connection and try again."
        | "تعذّر تنزيل المعاينة. تحقق من اتصالك ثم حاول مرة أخرى.";
    c_downloading: "Downloading…"
        | "جارٍ التنزيل…";
    c_no_shortcut: "Shortcut not set"
        | "لم يُعيَّن اختصار";
    ai_key_save_tip: "Save the API key"
        | "حفظ مفتاح API";
    ai_key_replace_tip: "Replace the API key"
        | "استبدال مفتاح API";
    ai_key_remove_tip: "Remove the API key"
        | "إزالة مفتاح API";
    ai_key_keep_tip: "Keep the saved API key"
        | "الإبقاء على مفتاح API المحفوظ";
    ai_key_free: "Get a free key"
        | "احصل على مفتاح مجاني";
    ai_url_lan: "Plain http on your local network: the key travels unencrypted"
        | "اتصال http عادي على شبكتك المحلية: يُرسل المفتاح دون تشفير";
    or_off_title: "Not connected"
        | "غير متصل";
    or_off_desc: "Sign in once in your browser and OpenCircle saves a key on this PC. Free models included, nothing to copy."
        | "سجّل الدخول مرة واحدة في متصفحك ويحفظ OpenCircle مفتاحًا على هذا الجهاز. نماذج مجانية متاحة ولا شيء لنسخه.";
    or_off_cta: "Sign in with OpenRouter"
        | "تسجيل الدخول عبر OpenRouter";
    or_wait_title: "Finish in your browser"
        | "أكمل في متصفحك";
    or_wait_desc: "OpenRouter opened in your browser. Allow access there and this page updates by itself."
        | "فُتح OpenRouter في متصفحك. اسمح بالوصول هناك وتتحدّث هذه الصفحة تلقائيًا.";
    or_wait_status: "Waiting for the browser…"
        | "بانتظار المتصفح…";
    or_wait_again: "Start again"
        | "البدء من جديد";
    or_ok_title: "Connected"
        | "متصل";
    or_ok_saved: "key saved on this PC"
        | "المفتاح محفوظ على هذا الجهاز";
    or_ok_desc: "Signed in with OpenRouter."
        | "تم تسجيل الدخول عبر OpenRouter.";
    or_test: "Test"
        | "اختبار";
    or_disconnect: "Disconnect"
        | "قطع الاتصال";
    or_err_title: "Couldn’t sign in"
        | "تعذّر تسجيل الدخول";
    or_err_desc: "The sign-in wasn’t finished, so nothing was saved."
        | "لم يكتمل تسجيل الدخول، ولذلك لم يُحفظ شيء.";
    or_err_own: "Use my own provider and key"
        | "استخدام مزوّدي ومفتاحي";
    signin_page: "OpenCircle is connected. You can close this tab."
        | "تم ربط OpenCircle. يمكنك إغلاق هذا التبويب.";
    signin_ok_title: "You’re connected"
        | "تم الربط";
    signin_cancel_title: "Sign-in cancelled"
        | "أُلغي تسجيل الدخول";
    signin_cancel_line: "Nothing was saved. You can close this tab."
        | "لم يُحفظ شيء. يمكنك إغلاق هذا التبويب.";
    signin_fail_line: "Go back to OpenCircle and try again. You can close this tab."
        | "ارجع إلى OpenCircle وحاول مرة أخرى. يمكنك إغلاق هذا التبويب.";
    signin_mismatch: "The sign-in answer didn't match. Try again."
        | "لم يتطابق رد تسجيل الدخول. حاول مرة أخرى.";
    signin_denied: "OpenRouter didn't give access. Try again."
        | "لم يمنح OpenRouter الإذن. حاول مرة أخرى.";
    signin_offline: "No connection to OpenRouter. Check your internet and try again."
        | "لا يوجد اتصال بـ OpenRouter. تحقّق من الإنترنت وحاول مرة أخرى.";
    signin_refused: "OpenRouter refused the sign-in (it may have expired). Try again."
        | "رفض OpenRouter تسجيل الدخول (ربما انتهت صلاحيته). حاول مرة أخرى.";
    signin_busy: "OpenRouter isn't answering right now. Try again in a moment."
        | "لا يستجيب OpenRouter الآن. حاول بعد قليل.";
    signin_browser: "Couldn't open your browser."
        | "تعذّر فتح المتصفح.";
    signin_timeout: "The sign-in wasn't finished in 5 minutes. Try again."
        | "لم يكتمل تسجيل الدخول خلال 5 دقائق. حاول مرة أخرى.";
    song_key_ph: "Paste your AudD API token"
        | "الصق رمز AudD API الخاص بك";
    song_key: "AudD API token"
        | "رمز AudD API";
    song_key_save_tip: "Save the AudD token"
        | "حفظ رمز AudD";
    song_key_replace_tip: "Replace the AudD token"
        | "استبدال رمز AudD";
    song_key_remove_tip: "Remove the AudD token"
        | "إزالة رمز AudD";
    song_key_keep_tip: "Keep the saved AudD token"
        | "الإبقاء على رمز AudD المحفوظ";
    key_checking: "Checking…"
        | "جارٍ التحقق…";
    key_saving: "Saving…"
        | "جارٍ الحفظ…";
    key_removing: "Removing…"
        | "جارٍ الإزالة…";
    key_paste_first: "Paste your key first"
        | "الصق مفتاحك أولًا";
    g_restart_now: "Restart now"
        | "إعادة التشغيل الآن";
    g_get_it: "Get it"
        | "احصل عليه";
    g_whats_new: "What's new"
        | "ما الجديد";
    g_folder_system: "Chosen by your system"
        | "يختاره نظامك";
    g_folder_tip_reset: "Use the system's folder"
        | "استخدام مجلد النظام";
    a_reduce_win: "Follows Windows' Show animations setting: off there, pages and widgets move without transitions"
        | "يتبع إعداد «إظهار الحركات» في Windows: عند إيقافه تتبدّل الصفحات والأدوات دون انتقالات";
    a_reduce_linux: "Follows your desktop's animation setting: off there, pages and widgets move without transitions"
        | "يتبع إعداد الحركات في سطح المكتب: عند إيقافه تتبدّل الصفحات والأدوات دون انتقالات";
    l_themes_open_arrow: "Open Appearance →"
        | "فتح «المظهر» ←";
    ai_hist_off: "Off: no chat is kept. Turn it on in History"
        | "متوقف: لا تُحفظ أي محادثة. فعّله من «السجل»";
    ai_model_type: "Type or load a model id"
        | "اكتب مُعرّف نموذج أو حمّل القائمة";
    c_cancel: "Cancel"
        | "إلغاء";
    t_engine_desc_src: "Auto picks the best for the language on screen. Fast: Windows' own; Accurate: PaddleOCR"
        | "«تلقائي» يختار الأنسب للغة الظاهرة على الشاشة. «سريع»: قارئ Windows نفسه؛ «دقيق»: PaddleOCR";
    t_note_lang: "Windows has no text recognition for {}. Using the downloaded reader."
        | "لا يتوفر في Windows تعرّف على نصوص {}. يُستخدم القارئ الذي نُزّل.";
    tr_engine_ai: "Your AI provider; can be much slower than Local, free models especially; Local when it isn't set up"
        | "مزوّد الذكاء الاصطناعي لديك؛ قد يكون أبطأ بكثير من المحلي، خاصةً النماذج المجانية؛ وتُستخدم الترجمة المحلية إن لم يكن معدًّا";
    tr_no_model: "No local model for this pair yet (coming in a future update): choose AI to translate it"
        | "لا يوجد نموذج محلي لهذا الزوج بعد (يأتي في تحديث قادم): اختر الذكاء الاصطناعي لترجمته";
    tr_live_tip: "Live translate refresh interval"
        | "فاصل تحديث الترجمة الحية";
    tr_live: "Live refresh"
        | "التحديث الحي";
    tr_live_desc: "Milliseconds between updates in live translate"
        | "المدة بين تحديثات الترجمة الحية بالمللي ثانية";
    s_prtsc: "Print Screen key"
        | "مفتاح Print Screen";
    s_prtsc_settings: "Open Windows settings"
        | "فتح إعدادات Windows";
    s_recent_off: "Off: nothing is kept. Turn it on in History"
        | "متوقف: لا يُحفظ شيء. فعّله من «السجل»";
    h_counting: "Counting…"
        | "جارٍ العدّ…";
    h_delete_all: "Delete all"
        | "حذف الكل";
    h_delete_ask: "Delete every kept capture and chat? This can't be undone"
        | "هل تحذف كل اللقطات والمحادثات المحفوظة؟ لا يمكن التراجع عن ذلك";
    k_open_tip: "Circle to Search shortcut"
        | "اختصار البحث بالدائرة";
    k_esc: "Esc cancels"
        | "Esc يلغي";
    cu_choose: "Choose colours"
        | "اختر الألوان";
    cu_look_colours: "Look colours"
        | "ألوان المظهر";
    cu_first: "First colour"
        | "اللون الأول";
    cu_second: "Second colour"
        | "اللون الثاني";
    cu_dim_tip: "Dim strength"
        | "قوة التعتيم";
    cu_bars: "Bars and pills"
        | "الأشرطة والأزرار";
    cu_bars_desc: "The action bar, chips and panels"
        | "شريط الإجراءات والشارات واللوحات";
    cu_style_choose: "Choose a style"
        | "اختر نمطًا";
    cu_bar_style: "Bar style"
        | "نمط الشريط";
    cu_live: "Live"
        | "الحي";
    cu_aurora: "Aurora"
        | "الشفق";
    cu_sunset: "Sunset"
        | "الغروب";
    cu_ocean: "Ocean"
        | "المحيط";
    cu_neon: "Neon"
        | "نيون";
    cu_mono: "Mono"
        | "أحادي";
    cu_glass: "Glass (app theme)"
        | "زجاج (سمة التطبيق)";
    cu_glass_dark: "Dark glass"
        | "زجاج داكن";
    cu_glass_light: "Light glass"
        | "زجاج فاتح";
    cu_solid: "Solid"
        | "مُصمت";
    cu_outline: "Outline"
        | "حدّ خارجي";
    song_privacy: "When you press the music button, a ~10-second clip of the audio you choose is sent to AudD. Nothing is recorded at any other time."
        | "عندما تضغط زر الموسيقى، يُرسَل مقطع مدته 10 ثوانٍ تقريبًا من الصوت الذي تختاره إلى AudD. لا يُسجَّل شيء في أي وقت آخر.";
    song_service: "Service"
        | "الخدمة";
    song_need_key: "Free fingerprint lookups can't name a short clip, so this needs your own key"
        | "البحث المجاني بالبصمة لا يتعرّف على مقطع قصير، لذا تحتاج هذه الميزة إلى مفتاحك الخاص";
    song_sign_up: "Sign up at dashboard.audd.io and paste your token. Kept in your system keyring"
        | "سجّل في dashboard.audd.io والصق رمزك. يُحفظ في مخزن مفاتيح النظام";
    song_listen: "Listen to"
        | "الاستماع إلى";
    song_pc_desc: "What this PC plays: a video, a game, a stream"
        | "ما يشغّله هذا الجهاز: فيديو أو لعبة أو بث";
    song_mic_desc: "Your microphone: music playing near you"
        | "الميكروفون: الموسيقى التي تُعزف بالقرب منك";
    song_pc: "This PC"
        | "هذا الجهاز";
    song_mic: "Microphone"
        | "الميكروفون";
    song_recent: "Recent songs, kept only on this PC. Off deletes them"
        | "الأغاني الأخيرة، محفوظة على هذا الجهاز فقط. الإيقاف يحذفها";
    k_translate_live: "Translate (live, Beta)"
        | "ترجمة (حية، تجريبية)";
    k_last_region: "The last region"
        | "آخر منطقة";
    k_window: "The window you click"
        | "النافذة التي تنقر عليها";
    k_song_desc: "Listens and names the song (needs a key)"
        | "يستمع ويتعرّف على الأغنية (يحتاج إلى مفتاح)";
    k_pin_desc: "Pick a part of a window: it floats on top, kept up to date"
        | "اختر جزءًا من نافذة: يطفو فوق النوافذ ويبقى محدَّثًا";
    k_prtsc_windows: "Windows' screen capture uses this key"
        | "أداة التقاط الشاشة في Windows تستخدم هذا المفتاح";
    k_in_use: "In use: {}. {}"
        | "مستخدم: {}. {}";
    k_used_by: "Used by {}"
        | "يستخدمه {}";
    k_already: "Already used by {}"
        | "مستخدم بالفعل في {}";
    k_taken: "Taken by another app: pick another key"
        | "يستخدمه تطبيق آخر: اختر مفتاحًا آخر";
    k_no_service: "No shortcut service here: bind \"{}\" in your desktop's keyboard settings"
        | "لا توجد هنا خدمة اختصارات: اربط «{}» في إعدادات لوحة المفاتيح في سطح المكتب";
    win_invalid: "Some saved settings were invalid ({})"
        | "بعض الإعدادات المحفوظة كانت غير صالحة ({})";
    win_fix_first: "Fix the problems above first"
        | "أصلح المشكلات أعلاه أولًا";
    win_nothing: "Nothing to save"
        | "لا شيء للحفظ";
    win_save_failed: "Could not save: {}"
        | "تعذّر الحفظ: {}";
    o_waiting: "Waiting…"
        | "بانتظار الرد…";
    o_allowed: "Allowed"
        | "مسموح";
    o_answer: "Answer the dialog your desktop shows."
        | "أجب عن مربع الحوار الذي يعرضه سطح المكتب.";
    o_can_capture: "OpenCircle can capture your screen now."
        | "يستطيع OpenCircle الآن التقاط شاشتك.";
    o_said_no: "Your desktop said no. Try again, or allow it later."
        | "رفض سطح المكتب الطلب. حاول مرة أخرى، أو اسمح به لاحقًا.";
    o_not_allowed: "Not allowed ({}). Try again, or allow it later."
        | "غير مسموح ({}). حاول مرة أخرى، أو اسمح به لاحقًا.";
    o_needs_shots: "OpenCircle needs screenshot permission"
        | "يحتاج OpenCircle إلى إذن التقاط الشاشة";
    o_done_press: "OpenCircle runs in the tray. Press {}."
        | "يعمل OpenCircle في علبة النظام. اضغط {}.";
    o_shots_again: "Your desktop asks only while an OpenCircle window is in front. Click Allow, then Share (or Allow) in its dialog, and press your shortcut again."
        | "يسأل سطح المكتب فقط حين تكون إحدى نوافذ OpenCircle في المقدمة. انقر «سماح»، ثم «مشاركة» (أو «سماح») في مربع الحوار، ثم اضغط اختصارك مرة أخرى.";
    s_prtsc_desc: "Windows opens its own screen capture with it. To snip with Print Screen, turn off \"Use the Print screen key to open screen capture\" in Windows"
        | "يفتح Windows أداة التقاط الشاشة الخاصة به بهذا المفتاح. لالتقاط الشاشة بمفتاح Print Screen، أوقف في Windows الخيار «Use the Print screen key to open screen capture»";
    song_token: "API token"
        | "رمز API";
    k_live_pin: "Live pin"
        | "التثبيت الحي";
    k_record_video: "Record video"
        | "تسجيل فيديو";
    k_record_audio: "Record audio"
        | "تسجيل صوت";

    // ---- added in part 2a (tray, update widgets, pills, model downloads,
    // translate pill and picker, backend states): for the owner's native review ----
    tray_circle: "Circle to Search"
        | "البحث بالدائرة";
    tray_translate: "Translate screen"
        | "ترجمة الشاشة";
    tray_click_pins: "Make pins clickable"
        | "جعل المثبّتات قابلة للنقر";
    tray_settings: "Settings…"
        | "الإعدادات…";
    tray_quit: "Quit"
        | "خروج";
    tray_update: "Restart to update"
        | "أعد التشغيل للتحديث";
    tray_update_v: "Restart to update ({})"
        | "أعد التشغيل للتحديث ({})";
    tray_get_v: "Get OpenCircle {}"
        | "احصل على OpenCircle {}";
    tray_tip: "OpenCircle · {}"
        | "OpenCircle · {}";
    tray_save: "Save…"
        | "حفظ…";
    up_out: "OpenCircle {} is out"
        | "صدر OpenCircle {}";
    up_ready: "OpenCircle {} is ready"
        | "OpenCircle {} جاهز";
    up_updating: "Updating OpenCircle…"
        | "جارٍ تحديث OpenCircle…";
    up_updated: "Updated to {}"
        | "تم التحديث إلى {}";
    up_line_restart: "Installs when you restart OpenCircle"
        | "يُثبَّت عند إعادة تشغيل OpenCircle";
    up_line_setup: "Windows asks once for permission to install"
        | "سيطلب Windows إذنًا مرة واحدة للتثبيت";
    up_line_getit: "Update it with your package manager or the release page"
        | "حدّثه عبر مدير الحزم أو صفحة الإصدار";
    // added for stores: a package manager owns this copy (opencircle.managed)
    up_managed_winget: "Updates are managed by winget: run winget upgrade OpenCircle"
        | "تُدار التحديثات بواسطة winget: شغّل winget upgrade OpenCircle";
    up_managed_scoop: "Updates are managed by Scoop: run scoop update opencircle"
        | "تُدار التحديثات بواسطة Scoop: شغّل scoop update opencircle";
    up_managed_store: "Updates come from the Microsoft Store"
        | "تأتي التحديثات من Microsoft Store";
    g_start_policy: "Turned on by your organisation"
        | "تم تشغيله بواسطة مؤسستك";
    g_start_blocked: "Turned off in Windows Settings > Apps > Startup"
        | "تم إيقافه في إعدادات Windows > التطبيقات > بدء التشغيل";
    up_managed_other: "Updates are managed by your package manager"
        | "تُدار التحديثات بواسطة مدير الحزم لديك";
    up_line_back: "Back in a few seconds"
        | "نعود خلال ثوانٍ";
    up_later: "Later"
        | "لاحقًا";
    wn_title: "What's new in OpenCircle {}"
        | "ما الجديد في OpenCircle {}";
    wn_installed: "Updated just now"
        | "تم التحديث للتو";
    wn_highlights: "Highlights"
        | "أبرز التغييرات";
    wn_more: "{} more in the full release notes"
        | "{} أخرى في ملاحظات الإصدار الكاملة";
    wn_fixes: "Fixes"
        | "الإصلاحات";
    wn_upgrade: "Upgrade notes"
        | "ملاحظات الترقية";
    wn_done: "Done"
        | "تم";
    wn_full: "Full release notes"
        | "ملاحظات الإصدار الكاملة";
    pill_copied: "Copied"
        | "تم النسخ";
    pill_copy_failed: "Couldn't copy. Close what holds the clipboard and try again."
        | "تعذّر النسخ. أغلق ما يستخدم الحافظة وحاول مرة أخرى.";
    pill_cant_copy: "Couldn't copy"
        | "تعذّر النسخ";
    pill_saved: "Saved to {}"
        | "تم الحفظ في {}";
    pill_not_saved: "Couldn't save. Pick a folder you can write to in Settings."
        | "تعذّر الحفظ. اختر في الإعدادات مجلدًا يمكنك الكتابة فيه.";
    pill_no_browser: "Couldn't open your browser. Check that a default browser is set, then try again."
        | "تعذّر فتح المتصفح. تأكد من تعيين متصفح افتراضي ثم حاول مرة أخرى.";
    pill_diag: "Diagnostics copied"
        | "تم نسخ بيانات التشخيص";
    pill_pin_gone: "The pinned window closed"
        | "أُغلقت النافذة المثبّتة";
    pill_pin_still: "Can't follow this window: the pin stays still"
        | "تعذّرت متابعة هذه النافذة: يبقى التثبيت ثابتًا";
    pill_pins_max: "Up to 4 live pins: close one first"
        | "حتى 4 تثبيتات حيّة: أغلق أحدها أولًا";
    pill_pins_pick: "Pick a part of one window to pin it live"
        | "اختر جزءًا من نافذة واحدة لتثبيته حيًّا";
    pill_ctrl_moves: "Ctrl+drag moves"
        | "اسحب مع Ctrl للتحريك";
    pill_chat_pinned: "Pinned · the chat stays open over your apps"
        | "تم التثبيت · تبقى المحادثة مفتوحة فوق تطبيقاتك";
    pill_tray: "OpenCircle is running in the tray. Press {}."
        | "يعمل OpenCircle في علبة النظام. اضغط {}.";
    pill_taken_one: "{} is taken by another app: pick another key in Settings"
        | "{} مستخدم في تطبيق آخر: اختر مفتاحًا آخر في الإعدادات";
    pill_taken_many: "{} are taken by another app: pick another key in Settings"
        | "{} مستخدمة في تطبيق آخر: اختر مفاتيح أخرى في الإعدادات";
    md_header: "Local models"
        | "النماذج المحلية";
    md_ocr_name: "Text recognition"
        | "التعرّف على النص";
    md_ocr_title: "Text recognition needs a small download"
        | "يحتاج التعرّف على النص إلى تنزيل صغير";
    md_ocr_does: "Read text in images"
        | "قراءة النص في الصور";
    md_cut_name: "Cut out"
        | "إزالة الخلفية";
    md_cut_title: "Cut out needs a download"
        | "تحتاج إزالة الخلفية إلى تنزيل";
    md_cut_does: "Remove the background from pictures"
        | "إزالة الخلفية من الصور";
    md_scripts_name: "Text in other scripts"
        | "النص بالخطوط الأخرى";
    md_scripts_title: "This text needs another reader"
        | "يحتاج هذا النص إلى قارئ آخر";
    md_scripts_does: "Read Arabic, Cyrillic, Chinese and Japanese text"
        | "قراءة النص العربي والسيريلي والصيني والياباني";
    md_tr_name: "Local translation"
        | "الترجمة على الجهاز";
    md_tr_title: "Local translation needs a download"
        | "تحتاج الترجمة على الجهاز إلى تنزيل";
    md_tr_does: "Translate without internet"
        | "الترجمة دون إنترنت";
    md_meta: "{} · {} · from {}"
        | "{} · {} · من {}";
    md_downloading: "Downloading {}"
        | "جارٍ تنزيل {}";
    md_checking: "Checking your download"
        | "جارٍ فحص التنزيل";
    md_failed: "Download could not finish"
        | "تعذّر إكمال التنزيل";
    md_on_pc: "{} on this PC; none of your content is sent."
        | "{} على هذا الجهاز؛ ولا يُرسل أي من محتواك.";
    md_download: "Download"
        | "تنزيل";
    md_not_now: "Not now"
        | "ليس الآن";
    md_provider: "Use an AI provider instead"
        | "استخدام مزوّد ذكاء اصطناعي بدلًا من ذلك";
    md_retrying: "Retrying…"
        | "جارٍ إعادة المحاولة…";
    md_progress: "{}"
        | "{}";
    md_verifying: "Checking integrity and setting up on this PC…"
        | "جارٍ فحص السلامة والإعداد على هذا الجهاز…";
    md_try_again: "Try again"
        | "حاول مرة أخرى";
    md_failed_hint: "Try again in a minute. If it keeps failing, check your internet connection."
        | "حاول مرة أخرى بعد دقيقة. وإن استمر الفشل فتحقق من اتصالك بالإنترنت.";
    md_err_server: "The download server had a problem. Try again in a minute."
        | "واجه خادم التنزيل مشكلة. حاول مرة أخرى بعد دقيقة.";
    md_err_offline: "Could not reach the download server. Check your internet connection, then try again in a minute."
        | "تعذّر الوصول إلى خادم التنزيل. تحقق من اتصالك بالإنترنت ثم حاول مرة أخرى بعد دقيقة.";
    md_err_damaged: "The download was damaged. Try again."
        | "التنزيل تالف. حاول مرة أخرى.";
    md_err_other: "The download could not finish. Try again."
        | "تعذّر إكمال التنزيل. حاول مرة أخرى.";
    md_read_names: "Read {} text"
        | "قراءة نص {}";
    tp_online_local: "Online translation didn't answer; translated on this PC"
        | "لم تستجب الترجمة عبر الإنترنت؛ تُرجم النص على هذا الجهاز";
    tp_parts_failed: "{} parts not translated"
        | "أجزاء لم تُترجم: {}";
    tp_found: "{} text found"
        | "عُثر على نص بلغة {}";
    tp_get: "Get {} → {}"
        | "تنزيل {} ← {}";
    tp_translating: "Translating…"
        | "جارٍ الترجمة…";
    tp_failed: "Translation could not finish"
        | "تعذّر إكمال الترجمة";
    tp_model_broke: "The translation model on this PC could not start"
        | "تعذّر تشغيل نموذج الترجمة على هذا الجهاز";
    tp_selection_only: "Selected text only"
        | "النص المحدد فقط";
    tp_repair: "Repair model"
        | "إصلاح النموذج";
    tp_set_up_ai: "Set up AI"
        | "إعداد الذكاء الاصطناعي";
    tp_thinking: "Thinking…"
        | "جارٍ التفكير…";
    tp_explain: "Explain"
        | "اشرح";
    pk_suggested: "Suggested"
        | "مقترحة";
    pk_recent: "Recent"
        | "الأخيرة";
    pk_all: "All languages"
        | "كل اللغات";
    pk_detect_long: "Detect language"
        | "اكتشاف اللغة";
    pk_detect: "Detect"
        | "اكتشاف";
    pk_search: "Search languages"
        | "ابحث عن لغة";
    pk_none: "No language found"
        | "لا توجد لغة";
    pk_needs_ai: "Needs AI · no local model yet"
        | "يحتاج الذكاء الاصطناعي · لا نموذج دون اتصال بعد";
    // update status line (Settings > General) and the answers to Check now
    us_updates: "Updates"
        | "التحديثات";
    us_have: "You have {} · {}"
        | "لديك {} · {}";
    us_never: "not checked yet"
        | "لم يُفحص بعد";
    us_just: "checked just now"
        | "تم الفحص للتو";
    us_min: "checked {} min ago"
        | "تم الفحص قبل {} د";
    us_hours: "checked {} h ago"
        | "تم الفحص قبل {} س";
    us_yesterday: "checked yesterday"
        | "تم الفحص أمس";
    us_days_one: "checked 1 day ago"
        | "تم الفحص قبل يوم واحد";
    us_days_two: "checked 2 days ago"
        | "تم الفحص قبل يومين";
    us_days_few: "checked {} days ago"
        | "تم الفحص قبل {} أيام";
    us_days_many: "checked {} days ago"
        | "تم الفحص قبل {} يومًا";
    ua_wait: "GitHub asks to wait: try again in {} min"
        | "يطلب GitHub الانتظار: حاول مرة أخرى بعد {} د";
    ua_unreachable: "could not reach GitHub: try again later"
        | "تعذّر الوصول إلى GitHub: حاول لاحقًا";
    ua_out: "OpenCircle {} is out: get it from the release page"
        | "صدر OpenCircle {}: احصل عليه من صفحة الإصدار";
    ua_ready: "OpenCircle {} is ready: restart OpenCircle to install it"
        | "OpenCircle {} جاهز: أعد تشغيل OpenCircle لتثبيته";
    ua_current: "OpenCircle {} is up to date"
        | "OpenCircle {} محدّث";
    ua_dev: "this is a development build: it does not update itself"
        | "هذه نسخة تطوير: لا تحدّث نفسها";
    ua_nofolder: "no data folder: not installed"
        | "لا يوجد مجلد بيانات: لم يُثبَّت";
    ua_unverified: "OpenCircle {} could not be verified: not installed"
        | "تعذّر التحقق من OpenCircle {}: لم يُثبَّت";
    rv_unicode: "Used by GNOME for Unicode input"
        | "يستخدمه GNOME لإدخال Unicode";
    rv_unicode_keys: "Used by GNOME for Unicode input (Ctrl+Shift+U)"
        | "يستخدمه GNOME لإدخال Unicode (Ctrl+Shift+U)";
    rv_screens: "Used by GNOME for screenshots"
        | "يستخدمه GNOME للقطات الشاشة";
    rv_super: "Super shortcuts are reserved by GNOME"
        | "اختصارات مفتاح Super محجوزة لدى GNOME";
    pr_provider: "Choose a provider (the settings file couldn't be read)"
        | "اختر مزوّدًا (تعذّرت قراءة ملف الإعدادات)";
    pr_model: "Choose a model"
        | "اختر نموذجًا";
    pr_url: "Enter your server's URL"
        | "أدخل عنوان خادمك";
    pr_url_bad: "Enter a valid server URL (https://…)"
        | "أدخل عنوان خادم صالحًا (https://…)";
    pr_invalid: "This value isn't valid"
        | "هذه القيمة غير صالحة";
    ml_free_at: "Free at {}"
        | "مجاني لدى {}";
    ml_free_tier: "Free tier at {}"
        | "باقة مجانية لدى {}";
    ml_paid: "Paid at {}"
        | "مدفوع لدى {}";
    ml_pricing: "Pricing is set by {}"
        | "الأسعار يحددها {}";
    ml_load: "Load models from {}"
        | "تحميل النماذج من {}";
    ml_loading: "Loading models…"
        | "جارٍ تحميل النماذج…";
    ml_search: "Search or type a model id"
        | "ابحث أو اكتب معرّف نموذج";
    ml_use: "Use “{}”"
        | "استخدام «{}»";
    ml_count: "{} models from {}"
        | "{} نموذجًا من {}";
    ml_the_provider: "the provider"
        | "المزوّد";
    ml_err_set_up: "Set up this provider first (key, model or server)."
        | "أعدّ هذا المزوّد أولًا (المفتاح أو النموذج أو الخادم).";
    ml_err_auth: "The provider refused the key. Check it in Settings."
        | "رفض المزوّد المفتاح. تحقق منه في الإعدادات.";
    ml_err_limit: "Too many requests. Try again in a minute."
        | "طلبات كثيرة جدًا. حاول مرة أخرى بعد دقيقة.";
    ml_err_server: "The provider had a problem. Try again later."
        | "واجه المزوّد مشكلة. حاول لاحقًا.";
    ml_err_network: "Could not reach the provider. Check your connection."
        | "تعذّر الوصول إلى المزوّد. تحقق من اتصالك.";
    ml_err_other: "The provider's answer could not be used."
        | "تعذّر استخدام إجابة المزوّد.";
    prov_local: "{} (local)"
        | "{} (محلي)";
    prov_custom: "Custom server"
        | "خادم مخصّص";
    sc_unknown: "Unknown key “{}”"
        | "مفتاح غير معروف «{}»";
    sc_shape: "Use modifiers, then one key, like Ctrl+Shift+Space"
        | "استخدم مفاتيح التعديل ثم مفتاحًا واحدًا، مثل Ctrl+Shift+Space";
    sc_modifier: "Needs at least one modifier (Ctrl, Alt, Shift, Super)"
        | "يلزم مفتاح تعديل واحد على الأقل (Ctrl أو Alt أو Shift أو Super)";
    wn_empty: "See the release page for what changed."
        | "راجع صفحة الإصدار لمعرفة ما تغيّر.";

    // ---------- added with the kit leftovers (the Setup and uninstall window; owner's check) ----------
    su_window_title: "OpenCircle Setup"
        | "إعداد OpenCircle";
    su_title: "OpenCircle"
        | "OpenCircle";
    su_ready: "OpenCircle is ready"
        | "OpenCircle جاهز";
    su_intro: "Circle anything on your screen to search, read text, translate in place, or ask AI."
        | "أحِط أي شيء على شاشتك بدائرة لتبحث عنه أو تقرأ نصه أو تترجمه في مكانه أو تسأل عنه الذكاء الاصطناعي.";
    su_installed: "Installed cleanly. Press {} anytime to circle your screen."
        | "اكتمل التثبيت. اضغط {} في أي وقت لتحيط شاشتك بدائرة.";
    su_install: "Install OpenCircle"
        | "تثبيت OpenCircle";
    su_update: "Update OpenCircle"
        | "تحديث OpenCircle";
    su_repair: "Repair OpenCircle"
        | "إصلاح OpenCircle";
    su_customize: "Customize install"
        | "تخصيص التثبيت";
    su_for_everyone: "For everyone on this PC"
        | "لكل مستخدمي هذا الجهاز";
    su_replaces: "Updates v{} · keeps your settings"
        | "يحدّث v{} · ويُبقي إعداداتك";
    su_same: "Already installed · repairs it"
        | "مثبّت بالفعل · سيُصلحه";
    su_folder: "Folder"
        | "المجلد";
    su_preparing: "Preparing…"
        | "جارٍ التحضير…";
    su_copying: "Installing OpenCircle to your PC…"
        | "جارٍ تثبيت OpenCircle على جهازك…";
    su_finishing: "Finishing…"
        | "جارٍ الإنهاء…";
    su_launch: "Launch OpenCircle"
        | "تشغيل OpenCircle";
    su_starting: "Starting OpenCircle…"
        | "جارٍ تشغيل OpenCircle…";
    su_start_with_windows: "Start with Windows"
        | "التشغيل مع بدء Windows";
    su_pick_title: "Choose where to install OpenCircle"
        | "اختر مكان تثبيت OpenCircle";
    su_uninstall_title: "Uninstall OpenCircle"
        | "إزالة OpenCircle";
    su_uninstall_intro: "Removes OpenCircle from this PC. Your settings can stay for a later install."
        | "يزيل OpenCircle من هذا الجهاز. يمكن أن تبقى إعداداتك لتثبيت لاحق.";
    su_uninstall_intro_remove: "Removes OpenCircle from this PC, with its settings, models and keys."
        | "يزيل OpenCircle من هذا الجهاز مع إعداداته ونماذجه ومفاتيحه.";
    su_uninstall: "Uninstall"
        | "إزالة";
    su_your_data: "Settings, models and keys"
        | "الإعدادات والنماذج والمفاتيح";
    su_keep: "Keep"
        | "إبقاء";
    su_remove: "Remove"
        | "إزالة";
    su_removing: "Removing OpenCircle…"
        | "جارٍ إزالة OpenCircle…";
    su_closing_when_done: "Closing when it is done…"
        | "سيُغلق عند الانتهاء…";
    su_removed: "OpenCircle was removed"
        | "أُزيل OpenCircle";
    su_removed_kept: "Your settings, models and keys are kept for a later install."
        | "أُبقيت إعداداتك ونماذجك ومفاتيحك لتثبيت لاحق.";
    su_removed_all: "Your settings, models and keys were removed too."
        | "أُزيلت إعداداتك ونماذجك ومفاتيحك أيضًا.";
    su_close: "Close"
        | "إغلاق";
    su_no_folder: "Choose a folder."
        | "اختر مجلدًا.";
    su_not_local: "Use a folder on this PC, like {}."
        | "استخدم مجلدًا على هذا الجهاز، مثل {}.";
    su_drive_root: "Choose a folder, not a whole drive."
        | "اختر مجلدًا، لا قرصًا كاملًا.";
    su_bad_character: "A folder name can't contain {}."
        | "لا يمكن أن يحتوي اسم المجلد على {}.";
    su_reserved: "Windows reserves that name. Choose another."
        | "يحجز Windows هذا الاسم. اختر اسمًا آخر.";
    su_too_long: "That path is too long. Choose a shorter one."
        | "هذا المسار طويل جدًا. اختر مسارًا أقصر.";
    su_err_cancelled: "Setup was cancelled."
        | "أُلغي الإعداد.";
    su_err_busy: "Another installation is running. Wait for it to finish, then try again."
        | "يجري تثبيت آخر. انتظر حتى ينتهي ثم حاول مرة أخرى.";
    su_err_denied: "Windows did not allow the install. Try again and choose Yes when Windows asks."
        | "لم يسمح Windows بالتثبيت. حاول مرة أخرى واختر «نعم» عندما يسأل Windows.";
    su_err_other_version: "Another version of OpenCircle is installed. Remove it in Settings > Apps first."
        | "إصدار آخر من OpenCircle مثبّت. أزله أولًا من الإعدادات > التطبيقات.";
    su_err_code: "Setup could not finish (Windows Installer error {})."
        | "تعذّر إكمال الإعداد (خطأ Windows Installer رقم {}).";
    su_err_windows_only: "The setup runs on Windows only."
        | "يعمل الإعداد على Windows فقط.";
    su_not_started: "OpenCircle did not start. Start it from the Start menu."
        | "لم يبدأ OpenCircle. شغّله من قائمة ابدأ.";
    su_forget_ask: "Also remove your OpenCircle settings, downloaded models and saved keys?\n\nChoose No to keep them for a later install."
        | "هل تريد أيضًا إزالة إعدادات OpenCircle والنماذج التي نزّلتها والمفاتيح المحفوظة؟\n\nاختر «لا» لإبقائها لتثبيت لاحق.";
    // added in part 2b: the overlay's bar, hints and action names
    c_copy: "Copy"
        | "نسخ";
    c_save: "Save"
        | "حفظ";
    act_search: "Search in browser"
        | "بحث في المتصفح";
    act_copy_text: "Copy text"
        | "نسخ النص";
    act_translate: "Translate"
        | "ترجمة";
    // the right-click menu on selected text (#201)
    ctx_search: "Search the web"
        | "بحث في الويب";
    ctx_select_all: "Select all text"
        | "تحديد كل النص";
    ctx_open_link: "Open {}"
        | "فتح {}";
    ctx_send_email: "Send email to {}"
        | "إرسال بريد إلى {}";
    tp_show_translation: "Show translation"
        | "إظهار الترجمة";
    st_not_for_tool: "Not for this tool"
        | "لا ينطبق على هذه الأداة";
    sn_why_capturing:"Finish the long capture first"
        | "أنهِ الالتقاط الطويل أولًا";
    sn_why_no_long: "Not available on this desktop"
        | "غير متاح على سطح المكتب هذا";
    sn_why_live_only: "Only over the live screen"
        | "متاح فقط فوق الشاشة المباشرة";
    bar_key_copy: "copy"
        | "نسخ";
    bar_key_save: "save"
        | "حفظ";
    bar_press_key: "Press {}"
        | "اضغط {}";
    bar_hint: "Circle, drag or tap anything · Esc to close"
        | "ارسم دائرة أو اسحب أو انقر على أي شيء · Esc للإغلاق";
    bar_protected: "This window is protected; it can't be captured"
        | "هذه النافذة محمية؛ لا يمكن التقاطها";
    bar_ask_1: "Ask OpenCircle AI about your screen…"
        | "اسأل ذكاء OpenCircle الاصطناعي عن شاشتك…";
    bar_ask_2: "Ask AI about your screen…"
        | "اسأل الذكاء الاصطناعي عن شاشتك…";
    bar_ask_3: "Ask OpenCircle AI…"
        | "اسأل ذكاء OpenCircle…";
    bar_ask_4: "Ask AI…"
        | "اسأل الذكاء الاصطناعي…";
    bar_screen_in: "Screen included"
        | "الشاشة مضمّنة";
    bar_question_only: "Question only"
        | "السؤال فقط";
    bar_open_chat: "Open OpenCircle AI chat"
        | "فتح محادثة ذكاء OpenCircle";
    bar_live: "Live translate (Beta)"
        | "الترجمة الحية (تجريبي)";
    bar_song: "Song search"
        | "البحث عن أغنية";
    bar_snip_image: "Snip image"
        | "لقطة للصورة";
    bar_snip_screen: "Capture"
        | "الالتقاط";
    bar_select_text: "Select text"
        | "تحديد النص";
    bar_reading: "Reading text…"
        | "جارٍ قراءة النص…";
    bar_qr: "QR code: {}"
        | "رمز QR: {}";
    bar_qr_marks: "Hidden text-direction marks"
        | "علامات اتجاه نص مخفية";
    bar_open_link: "Open link · {}"
        | "فتح الرابط · {}";
    bar_open_host: "Open {}"
        | "فتح {}";
    bar_write_to: "Write {}"
        | "مراسلة {}";
    pill_failed: "That didn't work"
        | "لم تنجح العملية";
    pill_qr_copied: "QR text copied"
        | "تم نسخ نص رمز QR";
    pill_browser_short: "Couldn't open your browser"
        | "تعذّر فتح المتصفح";
    pill_text_copied: "Text copied"
        | "تم نسخ النص";
    pill_no_text_copied: "No text copied"
        | "لم يُنسخ أي نص";
    pre_explain: "Explain"
        | "اشرح";
    pre_summarize: "Summarize"
        | "لخّص";
    pre_scam: "Is this a scam?"
        | "هل هذا احتيال؟";
    pre_fact: "Fact-check"
        | "تحقق من الحقائق";
    pre_solve: "Solve step by step"
        | "حلّ خطوة بخطوة";
    // added in part 2b: the AI chat
    c_edit: "Edit"
        | "تعديل";
    chat_new: "+ New"
        | "+ جديدة";
    chat_new_tip: "New chat"
        | "محادثة جديدة";
    chat_unpin: "Unpin chat"
        | "إلغاء تثبيت المحادثة";
    chat_close: "Close chat"
        | "إغلاق المحادثة";
    chat_pin: "Pin chat"
        | "تثبيت المحادثة";
    chat_ready: "Getting ready…"
        | "جارٍ التحضير…";
    chat_thought: "Thought for {} s"
        | "فكّر لمدة {} ث";
    chat_opening: "Opening your browser…"
        | "جارٍ فتح المتصفح…";
    chat_regenerate: "Regenerate"
        | "إعادة التوليد";
    chat_lens: "Search the image with Lens"
        | "البحث عن الصورة عبر Lens";
    chat_stopped: "Stopped."
        | "أُوقف.";
    chat_intro: "Circle anything on your screen or ask a question below."
        | "ارسم دائرة حول أي شيء في شاشتك أو اطرح سؤالًا أدناه.";
    chat_region: "Selected screen region · {}"
        | "منطقة الشاشة المحددة · {}";
    chat_no_shot: "Screenshot not kept"
        | "لم تُحفظ لقطة الشاشة";
    chat_attached: "Screen selection attached"
        | "تم إرفاق تحديد الشاشة";
    chat_include: "Include screen"
        | "تضمين الشاشة";
    chat_stop: "Stop"
        | "إيقاف";
    chat_jump: "Jump to latest"
        | "إلى الأحدث";
    chat_web_ask: "Let the AI search the web for recent facts? Only the search words go to DuckDuckGo and Wikipedia, never your screen."
        | "هل تسمح للذكاء الاصطناعي بالبحث في الويب عن أحدث المعلومات؟ تُرسل كلمات البحث فقط إلى DuckDuckGo وWikipedia، ولا تُرسل شاشتك أبدًا.";
    chat_web_on: "Search the web"
        | "ابحث في الويب";
    chat_web_no: "Not now"
        | "ليس الآن";
    chat_web_off: "Web search is off in Settings. Turn it on to search for this?"
        | "البحث في الويب متوقف في الإعدادات. هل تريد تشغيله للبحث عن هذا؟";
    chat_web_turn_on: "Turn on"
        | "تشغيل";
    chat_web_down: "Web search isn't available right now, so this answer doesn't use it."
        | "البحث في الويب غير متاح الآن، لذا لا تعتمد هذه الإجابة عليه.";
    chat_sources: "Sources:"
        | "المصادر:";
    chat_send: "Send"
        | "إرسال";
    chat_back: "Back to the chat"
        | "العودة إلى المحادثة";
    chat_workspace: "Workspace"
        | "مساحة العمل";
    chat_tab_settings: "Settings"
        | "الإعدادات";
    chat_search: "Search chats…"
        | "ابحث في المحادثات…";
    chat_hist_off: "Chat history is off (Settings, Ask AI). Nothing is saved."
        | "سجل المحادثات متوقف (الإعدادات، صفحة «اسأل الذكاء الاصطناعي»). لا يُحفظ شيء.";
    chat_none: "No saved chats yet."
        | "لا توجد محادثات محفوظة بعد.";
    chat_no_match: "No matching conversations"
        | "لا توجد محادثات مطابقة";
    chat_clear: "Clear all"
        | "مسح الكل";
    chat_local: "Local on this PC"
        | "محلي على هذا الجهاز";
    chat_classifier: "This looks like a safety classifier: it rates messages instead of answering them. Pick a chat model."
        | "يبدو أن هذا مصنّف أمان: يقيّم الرسائل بدل أن يجيب عنها. اختر نموذج محادثة.";
    chat_open_ai: "Open AI & model settings →"
        | "فتح إعدادات الذكاء الاصطناعي والنموذج ←";
    chat_ph_first: "Message OpenCircle AI…"
        | "اكتب رسالة إلى ذكاء OpenCircle…";
    chat_ph_follow: "Ask a follow-up…"
        | "اطرح سؤال متابعة…";
    chat_just: "Just now"
        | "الآن";
    chat_min_ago: "{}m ago"
        | "قبل {} د";
    chat_hour_ago: "{}h ago"
        | "قبل {} س";
    chat_yesterday: "Yesterday"
        | "أمس";
    chat_opened: "Opened in your browser."
        | "فُتح في المتصفح.";
    chat_opened_short: "Opened in your browser"
        | "فُتح في المتصفح";
    chat_opened_sel: "Opened in your browser with your selection"
        | "فُتح في المتصفح مع تحديدك";
    chat_copied_dot: "Copied."
        | "تم النسخ.";
    chat_browser_name: "Browser (Google AI Mode)"
        | "المتصفح (Google AI Mode)";
    // the error cards (headline, fix) - the provider's own message stays as received
    err_unset: "AI isn't set up yet"
        | "لم يُعدّ الذكاء الاصطناعي بعد";
    err_auth: "The API key was rejected"
        | "رُفض مفتاح API";
    err_limit: "Too many requests, wait a moment"
        | "طلبات كثيرة جدًا، انتظر قليلًا";
    err_busy: "{} is busy right now"
        | "{} مشغول الآن";
    err_the_provider: "The AI provider"
        | "مزوّد الذكاء الاصطناعي";
    err_no_model: "This model isn't available"
        | "هذا النموذج غير متاح";
    err_turned_down: "{} turned the request down"
        | "رفض {} الطلب";
    err_blocked: "The answer was blocked"
        | "حُجبت الإجابة";
    err_no_conn: "No connection"
        | "لا يوجد اتصال";
    err_dropped: "The connection dropped"
        | "انقطع الاتصال";
    err_unreadable: "{} sent an answer OpenCircle can't read"
        | "أرسل {} إجابة لا يستطيع OpenCircle قراءتها";
    err_empty: "{} sent an empty answer"
        | "أرسل {} إجابة فارغة";
    err_empty_detail: "The model's reply had no text. Try again, or choose another model."
        | "لم يكن في رد النموذج أي نص. أعد المحاولة أو اختر نموذجا آخر.";
    err_local: "Local translation failed"
        | "فشلت الترجمة على الجهاز";
    err_already: "Already in {}"
        | "النص بـ{} بالفعل";
    err_browser: "Couldn't open your browser"
        | "تعذّر فتح المتصفح";
    err_declined: "The model declined to answer this request."
        | "رفض النموذج الإجابة عن هذا الطلب.";
    fix_model: "Choose another model"
        | "اختر نموذجًا آخر";
    fix_key: "Check the key"
        | "تحقق من المفتاح";
    fix_settings: "Open settings"
        | "فتح الإعدادات";
    fix_retry: "Retry"
        | "إعادة المحاولة";
    err_details: "Show details"
        | "إظهار التفاصيل";
    err_hide: "Hide details"
        | "إخفاء التفاصيل";
    chat_del: "Del"
        | "حذف";
    chat_load_failed: "Couldn't open that chat"
        | "تعذّر فتح هذه المحادثة";
    // added in part 2b: Snip (tool and group names, toolbar, panels, More, Steps, long capture, ruler, colour picker, freeze hints)
    tl_select: "Select"
        | "تحديد";
    tl_crop: "Crop"
        | "اقتصاص";
    tl_rect: "Rectangle"
        | "مستطيل";
    tl_ellipse: "Ellipse"
        | "شكل بيضاوي";
    tl_line: "Line"
        | "خط";
    tl_arrow: "Arrow"
        | "سهم";
    tl_arrow_label: "Arrow with a label"
        | "سهم بتسمية";
    tl_pen: "Pen"
        | "قلم";
    tl_highlighter: "Highlighter"
        | "قلم تمييز";
    tl_text: "Text"
        | "نص";
    tl_label: "Text on a background"
        | "نص على خلفية";
    tl_callout: "Callout"
        | "فقاعة";
    tl_step: "Numbered steps"
        | "خطوات مرقمة";
    tl_pointer: "Pointer"
        | "مؤشر";
    tl_blur: "Blur"
        | "تمويه";
    tl_redact: "Redact"
        | "حجب";
    tl_spotlight: "Spotlight"
        | "تسليط الضوء";
    tl_magnify: "Magnify"
        | "تكبير";
    sn_mag_circle: "Circle"
        | "دائرة";
    sn_mag_square: "Rounded square"
        | "مربع مستدير";
    grp_shapes: "Shapes"
        | "الأشكال";
    grp_draw: "Draw"
        | "الرسم";
    grp_hide: "Hide"
        | "الإخفاء";
    sn_move: "Move toolbar"
        | "تحريك شريط الأدوات";
    sn_drag_out: "Drag the picture into any app"
        | "اسحب الصورة إلى أي تطبيق";
    sn_colour: "Colour"
        | "اللون";
    sn_undo: "Undo"
        | "تراجع";
    rec_discarded: "Recording discarded"
        | "تم تجاهل التسجيل";
    rec_cleared: "Recordings removed: {}"
        | "أُزيلت التسجيلات: {}";
    sn_closed: "Snip closed"
        | "أُغلقت اللقطة";
    sn_redo: "Redo"
        | "إعادة";
    sn_more: "More"
        | "المزيد";
    sn_size: "Size"
        | "الحجم";
    sn_font_size: "Font size"
        | "حجم الخط";
    sn_outline: "Outline"
        | "الإطار";
    sn_fill: "Fill"
        | "التعبئة";
    sn_label: "Label"
        | "تسمية";
    sn_sans: "Sans"
        | "سانس";
    sn_serif: "Serif"
        | "سيريف";
    sn_mono: "Mono"
        | "أحادي";
    sn_none: "None"
        | "بلا";
    sn_back_outline: "Outline"
        | "إطار";
    sn_box: "Box"
        | "مربع";
    sn_bold: "Bold"
        | "عريض";
    sn_pointer: "Pointer"
        | "مؤشر";
    sn_legend: "Legend"
        | "وسيلة الإيضاح";
    sn_auto: "Auto"
        | "تلقائي";
    sn_brush: "Brush"
        | "الفرشاة";
    sn_light: "Light"
        | "خفيف";
    sn_medium: "Medium"
        | "متوسط";
    sn_strong: "Strong"
        | "قوي";
    sn_style_soft: "Soft"
        | "ناعم";
    sn_style_frost: "Frost"
        | "صقيع";
    sn_style_pixelate: "Pixelate"
        | "تبكسل";
    sn_style_blur: "Blur (look only)"
        | "تمويه (للمظهر فقط)";
    sn_style_frosted: "Frosted"
        | "زجاجي";
    sn_style_progressive: "Progressive"
        | "متدرّج";
    sn_looks_note: "For looks, not for secrets"
        | "للمظهر فقط، وليس للأسرار";
    sn_hide_shape: "Hide this shape"
        | "إخفاء هذا الشكل";
    sn_hide_outline: "Its outline"
        | "حدّه";
    sn_line_help: "Line help"
        | "مساعدة السطر";
    sn_uses_colour: "Uses the colour"
        | "يستخدم اللون";
    sn_steps_of: "{} of {} steps"
        | "{} من {} خطوات";
    sn_update_step: "Update step"
        | "حدّث الخطوة";
    sn_update_tip: "Update the step"
        | "حدّث الخطوة";
    sn_add_step: "Add step"
        | "أضف الخطوة";
    sn_add_tip: "Add as the next step"
        | "أضف كخطوة تالية";
    sn_steps_full: "Steps full"
        | "الخطوات ممتلئة";
    sn_steps_full_tip: "Steps full (12 of 12) · Copy all or clear to add more"
        | "الخطوات ممتلئة (12 من 12) · انسخ الكل أو امسح لإضافة المزيد";
    sn_long_capture: "Long capture"
        | "لقطة طويلة";
    sn_add_to_steps: "Add to steps"
        | "أضف إلى الخطوات";
    tl_eraser: "Eraser"
        | "ممحاة";
    sn_whole_drawing: "Whole drawing"
        | "الرسم كاملًا";
    tray_studio: "OpenCircle Studio"
        | "استوديو OpenCircle";
    st_title: "OpenCircle Studio"
        | "استوديو OpenCircle";
    st_empty_title: "No picture open"
        | "لا توجد صورة مفتوحة";
    st_empty_hint: "Drop a picture here, open one or paste one."
        | "أفلت صورة هنا، أو افتح صورة أو الصقها.";
    st_empty_steps_hint: "Your steps are on the right. Click one to open it."
        | "خطواتك في اللوحة الجانبية. اضغط على خطوة لفتحها.";
    st_open: "Open…"
        | "فتح…";
    st_paste: "Paste"
        | "لصق";
    st_size: "Size"
        | "الحجم";
    st_edit_text: "Edit text"
        | "تحرير النص";
    st_select_text: "Select text"
        | "تحديد النص";
    st_edit_pick: "Pick a line on the picture"
        | "اختر سطرًا على الصورة";
    st_edit_reading: "Finding the lines…"
        | "جارٍ البحث عن الأسطر…";
    st_edit_type: "Type the new text"
        | "اكتب النص الجديد";
    st_edit_done: "Done"
        | "تم";
    st_edit_failed: "This line can't be redrawn cleanly here"
        | "تعذّر إعادة رسم هذا السطر بشكل نظيف هنا";
    st_cut_out: "Cut out"
        | "إزالة الخلفية";
    st_cut_before: "Before"
        | "قبل";
    st_cut_after: "After"
        | "بعد";
    st_cut_note: "On this PC · Ctrl+Z brings the background back"
        | "على هذا الجهاز · Ctrl+Z يعيد الخلفية";
    st_cut_failed: "Couldn't cut out this picture"
        | "تعذّرت إزالة الخلفية من هذه الصورة";
    st_cut_nothing: "No background to remove here"
        | "لا توجد خلفية لإزالتها هنا";
    st_read_failed: "Couldn't read the text in this picture"
        | "تعذّرت قراءة النص في هذه الصورة";
    st_zoom_in: "Zoom in"
        | "تكبير";
    st_zoom_out: "Zoom out"
        | "تصغير";
    st_fit: "Fit"
        | "ملاءمة";
    st_ask_hint: "Your drawings are not saved yet."
        | "رسوماتك لم تُحفظ بعد.";
    st_ask_close: "Save the changes to this picture?"
        | "هل تحفظ التغييرات على هذه الصورة؟";
    st_dont_save: "Don't save"
        | "لا تحفظ";
    st_unreadable: "Couldn't open this picture"
        | "تعذّر فتح هذه الصورة";
    st_no_picture: "The clipboard has no picture"
        | "لا توجد صورة في الحافظة";
    st_open_title: "Open a picture"
        | "افتح صورة";
    st_pictures: "Pictures"
        | "الصور";
    st_steps: "Steps"
        | "الخطوات";
    st_step: "Step"
        | "الخطوة";
    st_steps_none: "No steps yet. In Snip, More > Add to steps puts a capture here."
        | "لا توجد خطوات بعد. في لقطة الشاشة، «المزيد» > «أضف إلى الخطوات» يضع اللقطة هنا.";
    st_step_tip: "Open on the canvas · drag to reorder"
        | "افتحها على اللوحة · اسحب لتغيير الترتيب";
    st_steps_hint: "Click opens a step. Drag to reorder."
        | "انقر لفتح الخطوة. اسحب لإعادة الترتيب.";
    st_export: "Export"
        | "تصدير";
    st_export_back: "Back to the steps"
        | "العودة إلى الخطوات";
    st_export_go: "Export…"
        | "تصدير…";
    st_export_md: "Markdown (.md + images)"
        | "Markdown (.md مع الصور)";
    st_export_html: "HTML page"
        | "صفحة HTML";
    st_export_images: "Images folder"
        | "مجلد صور";
    st_export_walkthrough: "Walkthrough: GIF, MP4, WebM…"
        | "شرح متحرك: GIF وMP4 وWebM…";
    st_walk_where: "Export the walkthrough"
        | "تصدير الشرح المتحرك";
    st_walk_cap: "A video is 4096 px on its long edge at most."
        | "الفيديو بطول 4096 بكسل على أطول ضلع كحد أقصى.";
    st_export_pic: "Picture"
        | "الصورة";
    st_export_walk: "Walkthrough"
        | "شرح متحرك";
    st_walk_format: "Format"
        | "الصيغة";
    st_walk_busy: "Encoding {} of {}…"
        | "جارٍ الترميز {} من {}…";
    st_pdf_note: "PDF: one page the picture's size"
        | "PDF: صفحة واحدة بحجم الصورة";
    st_lossless: "Lossless"
        | "بلا فقد";
    st_walk_from: "From"
        | "من";
    st_walk_steps: "Steps"
        | "الخطوات";
    st_walk_edits: "Edits of this picture"
        | "تعديلات هذه الصورة";
    st_walk_frame: "Frame time"
        | "مدة الإطار";
    st_walk_s: "s"
        | "ث";
    st_walk_number: "Number the frames"
        | "ترقيم الإطارات";
    st_walk_loop: "Loop"
        | "تكرار";
    st_walk_frames: "Frames"
        | "الإطارات";
    st_walk_about: "about"
        | "نحو";
    st_walk_note: "Draws each step as a frame; not a screen recording."
        | "يرسم كل خطوة كإطار؛ ليس تسجيلًا للشاشة.";
    st_walk_pc: "Made on this PC; nothing is uploaded."
        | "يُصنع على هذا الجهاز، ولا يُرفع شيء.";
    st_export_where: "Export the picture"
        | "تصدير الصورة";
    st_export_folder: "Choose a folder for the steps"
        | "اختر مجلدًا للخطوات";
    st_quality: "Quality"
        | "الجودة";
    st_original: "Original"
        | "الأصلي";
    st_exported_card: "Exported · {}"
        | "تم التصدير · {}";
    st_card_open: "Open"
        | "فتح";
    st_show_folder: "Show in folder"
        | "إظهار في المجلد";
    st_export_webp_big: "WebP can't hold a picture over 16,384 px on a side. Pick a smaller size, or another format."
        | "لا يتّسع WebP لصورة يتجاوز ضلعها 16384 بكسل. اختر حجمًا أصغر أو صيغة أخرى.";
    st_export_pdf_wide: "A PDF page can't be wider than 19,200 px. Pick a smaller size."
        | "لا يمكن أن يتجاوز عرض صفحة PDF 19200 بكسل. اختر حجمًا أصغر.";
    sn_pin: "Pin to screen"
        | "تثبيت على الشاشة";
    sn_pin_still: "Pin"
        | "تثبيت";
    sn_live_pin: "Live pin"
        | "تثبيت مباشر";
    sn_pin_hint: "Keeps this picture on top of your windows"
        | "يُبقي هذه الصورة فوق نوافذك";
    sn_live_pin_hint: "Keeps this area live on top of your windows"
        | "يُبقي هذه المنطقة حيّة فوق نوافذك";
    sn_share: "Share"
        | "مشاركة";
    sn_colour_picker: "Colour picker"
        | "منتقي الألوان";
    sn_ruler: "Screen ruler"
        | "مسطرة الشاشة";
    sn_show_original: "Show original"
        | "إظهار الأصل";
    sn_no_text: "No text found in this area"
        | "لا يوجد نص في هذه المنطقة";
    sn_one_screen: "Translate works on one screen at a time"
        | "الترجمة تعمل على شاشة واحدة في كل مرة";
    sn_opens_browser: "Opens in your browser with this picture"
        | "يفتح في متصفحك مع هذه الصورة";
    sn_nudge_px: "1 px"
        | "1 بكسل";
    sn_nudge_10: "10 px"
        | "10 بكسل";
    sn_nudge_resize: "Resize"
        | "تغيير الحجم";
    sn_nudge_copy: "Copy"
        | "نسخ";
    sn_nudge_back: "Back"
        | "رجوع";
    sn_hint_click_window: "Click a window"
        | "انقر على نافذة";
    sn_hint_drag: "Drag an area"
        | "اسحب منطقة";
    sn_hint_full: "Full screen (or wheel up)"
        | "ملء الشاشة (أو عجلة للأعلى)";
    sn_hint_all: "All screens"
        | "كل الشاشات";
    sn_hint_cancel: "Cancel"
        | "إلغاء";
    sn_hint_click_screen: "Click for this screen or drag an area · Esc to close"
        | "انقر لهذه الشاشة أو اسحب منطقة · Esc للإغلاق";
    sn_element: "Element"
        | "عنصر";
    sn_window: "Window"
        | "نافذة";
    sn_screen: "Screen"
        | "الشاشة";
    sn_recent_capture: "A recent capture"
        | "لقطة حديثة";
    sn_recent: "Recent"
        | "الأخيرة";
    sn_clear_recent: "Clear recent captures"
        | "مسح اللقطات الأخيرة";
    sn_capturing: "Capturing…"
        | "جارٍ الالتقاط…";
    sn_capturing_in: "Capturing in {} s · open a menu now"
        | "الالتقاط خلال {} ث · افتح قائمة الآن";
    sn_snapped: "Snapped"
        | "ملتقطة";
    sn_step_failed: "This step could not be added"
        | "تعذّرت إضافة هذه الخطوة";
    sn_step_failed_h: "A step could not be added"
        | "تعذّرت إضافة خطوة";
    sn_step_failed_d: "Capture it again; your other steps are safe."
        | "التقطها مرة أخرى؛ خطواتك الأخرى بأمان.";
    sn_step_again: "Capture again"
        | "التقاط مرة أخرى";
    cap_failed: "OpenCircle could not capture the screen"
        | "تعذّر على OpenCircle التقاط الشاشة";
    cap_failed_d: "The screen could not be read. Try again; if it keeps failing, restart OpenCircle."
        | "تعذّرت قراءة الشاشة. حاول مرة أخرى؛ وإن استمر الفشل فأعد تشغيل OpenCircle.";
    cap_failed_wayland: "Your desktop said no. Try again; if it keeps failing, allow it in the desktop's screen sharing settings."
        | "رفض سطح المكتب الطلب. حاول مرة أخرى؛ وإن استمر الفشل فاسمح بذلك من إعدادات مشاركة الشاشة.";
    sn_steps_cleared: "Steps cleared"
        | "مُسحت الخطوات";
    sn_step_copy_all: "Copy all"
        | "نسخ الكل";
    sn_step_studio: "Studio"
        | "استوديو";
    sn_step_clear: "Clear steps"
        | "مسح الخطوات";
    sn_step_tip: "Step · click to copy · double-click to edit"
        | "خطوة · انقر للنسخ · انقر مرتين للتعديل";
    sn_scroll_hint: "Scroll to capture the page"
        | "مرّر لالتقاط الصفحة";
    sn_page_jumped: "The page jumped: scroll back a little"
        | "قفزت الصفحة: مرّر للخلف قليلًا";
    sn_limit: "Limit reached"
        | "بلغت الحد";
    sn_scroll_back: "Scroll back"
        | "مرّر للخلف";
    sn_lc_tip: "Tip: drag just the part that scrolls for a cleaner page"
        | "نصيحة: اسحب الجزء الذي يتمرّر فقط لصفحة أنظف";
    sn_keys_after_done: "Keys work after Done"
        | "المفاتيح تعمل بعد «تم»";
    sn_px: "{} px"
        | "{} بكسل";
    sn_ruler_drag: "Drag to measure"
        | "اسحب للقياس";
    sn_ruler_gap: "Point at a gap"
        | "أشر إلى فراغ";
    sn_ruler_line: "Line: any angle (Shift: 45°)"
        | "خط: أي زاوية (Shift: 45°)";
    sn_ruler_across: "Across: to the nearest edges"
        | "أفقي: إلى أقرب حافتين";
    sn_ruler_updown: "Up and down: to the nearest edges"
        | "رأسي: إلى أقرب حافتين";
    sn_ruler_box: "Box: width × height"
        | "مربع: العرض × الارتفاع";
    sn_close: "Close"
        | "إغلاق";
    sn_pick_copies: "Click copies HEX"
        | "النقر ينسخ HEX";
    sn_pick_recent: "Picked colours show here"
        | "تظهر هنا الألوان المختارة";
    ps_red_short: "Red box"
        | "مربع أحمر";
    ps_hl_short: "Highlight"
        | "تمييز";
    sn_pick_image: "Pick a colour from the image"
        | "اختر لونًا من الصورة";
    cp_recent: "Recent"
        | "الأخيرة";
    sn_copy_style: "Copy style"
        | "نسخ النمط";
    sn_paste_style: "Paste style"
        | "لصق النمط";
    sn_presets: "Presets"
        | "الإعدادات المسبقة";
    // added in part 2b: pins, window titles, pills, the live controller and the song search
    pin_op_100: "Opacity: 100 %"
        | "الشفافية: 100 %";
    pin_op_80: "Opacity: 80 %"
        | "الشفافية: 80 %";
    pin_op_60: "Opacity: 60 %"
        | "الشفافية: 60 %";
    pin_op_40: "Opacity: 40 %"
        | "الشفافية: 40 %";
    pin_through: "Let clicks pass through (back: tray menu)"
        | "السماح بمرور النقرات (للعودة: قائمة علبة النظام)";
    pin_hold_ctrl: "Hold Ctrl to move or close"
        | "اضغط Ctrl مطولاً للتحريك أو الإغلاق";
    win_t_perm_head: "Screenshot permission"
        | "إذن التقاط الشاشة";
    win_t_pin: "OpenCircle pin"
        | "تثبيت OpenCircle";
    win_t_steps: "OpenCircle steps"
        | "خطوات OpenCircle";
    win_t_update: "OpenCircle update"
        | "تحديث OpenCircle";
    win_t_update_status: "OpenCircle update status"
        | "حالة تحديث OpenCircle";
    win_t_menu: "OpenCircle menu"
        | "قائمة OpenCircle";
    dlg_folder: "Choose the save folder"
        | "اختر مجلد الحفظ";
    pill_blank: "Nothing was sent: this area is one plain colour. Select an area with a picture or text in it."
        | "لم يُرسَل شيء: هذه المنطقة بلون واحد. حدّد منطقة فيها صورة أو نص.";
    pill_need_reader: "Get the text reader first: press Copy text in the overlay."
        | "نزّل قارئ النص أولًا: اضغط «نسخ النص» على الشاشة المجمّدة.";
    pill_no_text: "No text found in the selection."
        | "لم يُعثر على نص في التحديد.";
    chip_drag: "Drag"
        | "اسحب";
    lc_about: "{} (about {} MB)"
        | "{} (حوالي {} MB)";
    lc_resume: "Resume"
        | "استئناف";
    lc_pause: "Pause"
        | "إيقاف مؤقت";
    lc_hide: "Hide"
        | "إخفاء";
    lc_failed: "Download failed: {}"
        | "فشل التنزيل: {}";
    lc_needs: "Live translate needs {}. Download it? Nothing you translate leaves your PC."
        | "تحتاج الترجمة الحية إلى {}. هل تريد تنزيله؟ لا يغادر ما تترجمه جهازك.";
    sg_listening: "Listening… {} s"
        | "جارٍ الاستماع… {} ث";
    sg_identifying: "Identifying…"
        | "جارٍ التعرّف…";
    win_t_live: "OpenCircle live translate"
        | "الترجمة الحية في OpenCircle";
    win_t_live_ctl: "OpenCircle live translate controls"
        | "عناصر تحكم الترجمة الحية في OpenCircle";
    win_t_chat: "OpenCircle AI"
        | "ذكاء OpenCircle";
    live_note: "Games must run borderless or windowed"
        | "يجب تشغيل الألعاب بلا إطار أو في نافذة";
    // added for the model update (the lighter OptimaMT decoders, 2026-11-11)
    tp_updating: "Updating the translation model · {} of {}"
        | "جارٍ تحديث نموذج الترجمة · {} من {}";
    tp_update_paused: "Model update paused · it continues next time"
        | "توقّف تحديث النموذج مؤقتًا · يُستأنف في المرة القادمة";
    tr_models: "Translation models"
        | "نماذج الترجمة";
    tr_models_old: "{} of {} are an older, heavier version"
        | "{} من أصل {} نسخة أقدم وأثقل";
    tr_models_update: "Update now (about {})"
        | "التحديث الآن (نحو {})";
    tr_models_updating: "Updating · {} of {}"
        | "جارٍ التحديث · {} من {}";
    tr_models_current: "Your translation models are up to date."
        | "نماذج الترجمة لديك محدّثة.";
    tr_optima: "Local translation runs on OptimaMT models stored on this PC. Credits are in About."
        | "تعمل الترجمة المحلية بنماذج OptimaMT المخزّنة على جهازك. الشكر في «حول».";
    tr_optima_link: "OptimaMT on Hugging Face"
        | "OptimaMT على Hugging Face";
    // the per-game glossary (0.2.0, planning #13)
    gl_tip: "Glossary"
        | "قاموس المصطلحات";
    gl_tip_on: "Glossary: {}"
        | "قاموس المصطلحات: {}";
    gl_none: "None"
        | "بدون";
    gl_new: "New glossary"
        | "قاموس جديد";
    gl_edit: "Edit glossaries…"
        | "تحرير القواميس…";
    gl_row: "Glossary"
        | "قاموس المصطلحات";
    gl_row_desc: "A game's names and terms, kept as they are or always translated the same way"
        | "أسماء ومصطلحات لعبة، تبقى كما هي أو تُترجم دائمًا بالطريقة نفسها";
    gl_edit_btn: "Edit"
        | "تحرير";
    gl_choice: "{} · {}"
        | "{} · {}";
    gl_terms_one: "1 term"
        | "مصطلح واحد";
    gl_terms_two: "2 terms"
        | "مصطلحان";
    gl_terms_few: "{} terms"
        | "{} مصطلحات";
    gl_terms_many: "{} terms"
        | "{} مصطلحًا";
    gl_delete_glossary: "Delete glossary"
        | "حذف القاموس";
    gl_crumb: "Glossaries"
        | "القواميس";
    gl_rename: "Rename"
        | "إعادة تسمية";
    gl_import: "Import…"
        | "استيراد…";
    gl_export: "Export…"
        | "تصدير…";
    gl_delete: "Delete"
        | "حذف";
    gl_delete_q: "Delete the glossary “{}”?"
        | "حذف القاموس «{}»؟";
    gl_name: "Glossary name"
        | "اسم القاموس";
    gl_windows: "Use for windows named"
        | "استخدمه للنوافذ المسمّاة";
    gl_windows_desc: "Window titles that pick this glossary by themselves, separated by commas"
        | "عناوين نوافذ تختار هذا القاموس تلقائيًا، تفصل بينها فواصل";
    gl_search: "Search terms"
        | "ابحث في المصطلحات";
    gl_add: "Add term"
        | "إضافة مصطلح";
    gl_col_screen: "On screen"
        | "على الشاشة";
    gl_kept: "Kept as is"
        | "يبقى كما هو";
    gl_removed: "Term removed"
        | "أُزيل المصطلح";
    gl_undo: "Undo"
        | "تراجع";
    gl_merged: "{} terms added · {} kept yours · {} duplicates"
        | "أضيفت {} مصطلحات · بقيت {} من مصطلحاتك · {} مكرّرة";
    gl_too_big: "Importing would make this glossary too big (at most 5,000 terms and 1 MB). Nothing was changed."
        | "سيصبح هذا القاموس أكبر من الحد المسموح (5000 مصطلح و1 ميغابايت). لم يتغير شيء.";
    gl_more_rows: "{} more terms: search to narrow the list"
        | "{} مصطلحات أخرى: ابحث لتضييق القائمة";
    gl_hint: "Leave the translation empty to keep a name as it is."
        | "اترك الترجمة فارغة لإبقاء الاسم كما هو.";
    gl_empty: "No terms yet"
        | "لا مصطلحات بعد";
    gl_default_name: "New glossary"
        | "قاموس جديد";
    gl_failed: "Could not use the file: {}"
        | "تعذّر استخدام الملف: {}";
    dlg_gl_open: "Import a glossary"
        | "استيراد قاموس";
    dlg_gl_save: "Export the glossary"
        | "تصدير القاموس";
    gl_add_card: "Add to glossary"
        | "إضافة إلى القاموس";
    gl_keep: "Keep as is"
        | "يبقى كما هو";
    gl_always: "Always as"
        | "دائمًا";
    gl_in_glossary: "In"
        | "في";
    gl_save_tag: "“{}” saved · {}"
        | "حُفظ «{}» · {}";
    gl_names: "Names seen often"
        | "أسماء تتكرر";
    gl_names_tip: "{} · {} names to review"
        | "{} · {} أسماء للمراجعة";
    gl_translate_as: "Translate as…"
        | "ترجمتها إلى…";
    gl_reject: "Reject"
        | "رفض";
    gl_sug_save: "Save"
        | "حفظ";
    // added in the Arabic finish (the backend sentences the UI shows, 2026-11-12)
    tx_not_rgba: "The captured picture could not be read."
        | "تعذّرت قراءة الصورة الملتقطة.";
    tx_nothing_there: "Nothing to translate there."
        | "لا يوجد ما يُترجم هناك.";
    lv_capture_failed: "Couldn't capture the screen: {}"
        | "تعذّر التقاط الشاشة: {}";
    sh_title: "OpenCircle capture"
        | "لقطة OpenCircle";
    lc_what_ocr: "the {} text-recognition model"
        | "نموذج التعرّف على النص ({})";
    lc_what_pair: "the {} → {} local translation model"
        | "نموذج الترجمة المحلي {} ← {}";
    sc_latin: "Latin"
        | "اللاتينية";
    sc_arabic: "Arabic"
        | "العربية";
    sc_cyrillic: "Cyrillic"
        | "السيريلية";
    sc_cjk: "Chinese and Japanese"
        | "الصينية واليابانية";
    ai_bad_provider: "Your AI provider setting \"{}\" isn't recognised. Fix it in Settings > Ask AI."
        | "إعداد مزوّد الذكاء الاصطناعي «{}» غير معروف. أصلحه في الإعدادات > اسأل الذكاء الاصطناعي.";
    ai_unreadable: "Your settings file couldn't be read; AI is off until you fix it in Settings > Ask AI."
        | "تعذّرت قراءة ملف الإعدادات؛ الذكاء الاصطناعي متوقف حتى تصلحه في الإعدادات > اسأل الذكاء الاصطناعي.";
    ai_nothing_sent: "Nothing was sent anywhere."
        | "لم يُرسَل شيء إلى أي مكان.";
    ai_needs_key: "This needs an AI provider with an API key: Google AI Mode in your browser cannot send text back.\n\nIn Settings > Ask AI choose AI provider, pick yours and add your key."
        | "يتطلب هذا مزوّد ذكاء اصطناعي بمفتاح API: لا يستطيع وضع Google AI في متصفحك إرسال النص عائدًا.\n\nفي الإعدادات > اسأل الذكاء الاصطناعي اختر مزوّد الذكاء الاصطناعي ثم أضف مفتاحك.";
    ai_not_set_up: "AI is not set up yet: {}."
        | "لم يُعدّ الذكاء الاصطناعي بعد: {}.";
    ai_no_key: "no API key is saved"
        | "لا يوجد مفتاح API محفوظ";
    ai_no_endpoint: "no endpoint (base_url) is set"
        | "لم يُحدَّد عنوان الخادم (base_url)";
    ai_no_model: "no model is set"
        | "لم يُحدَّد نموذج";
    ai_steps: "1. In {} add:\n{}\n\n2. Save the API key in the system keyring, never in that file.\n{}\n\nThen restart OpenCircle and press A again.\n\nEasier: tray icon > Settings > Ask AI does all of this and needs no restart."
        | "1. في {} أضف:\n{}\n\n2. احفظ مفتاح API في سلسلة مفاتيح النظام، وليس في ذلك الملف.\n{}\n\nثم أعد تشغيل OpenCircle واضغط A مجددًا.\n\nالأسهل: أيقونة الشريط > الإعدادات > اسأل الذكاء الاصطناعي تفعل كل هذا دون إعادة تشغيل.";
    ai_config_file: "the OpenCircle config file"
        | "ملف إعدادات OpenCircle";
    ai_keyring_linux: "In a terminal: {}\nthen paste the key."
        | "في الطرفية: {}\nثم الصق المفتاح.";
    ai_keyring_windows: "Credential Manager > Windows Credentials > Add a generic credential:\naddress {}.opencircle, user name {}, password = the key."
        | "مدير بيانات الاعتماد > بيانات اعتماد Windows > إضافة بيانات اعتماد عامة:\nالعنوان {}.opencircle، اسم المستخدم {}، كلمة المرور = المفتاح.";
    ai_keyring_other: "Service \"opencircle\", account \"{}\"."
        | "الخدمة «opencircle»، الحساب «{}».";
    k_managed_gnome: "Your desktop manages this shortcut: change it in Settings → Apps → OpenCircle → Global Shortcuts"
        | "يدير سطح المكتب لديك هذا الاختصار: غيّره من الإعدادات ← التطبيقات ← OpenCircle ← الاختصارات العامة";
    k_managed_kde: "Your desktop manages this shortcut: change it in System Settings → Shortcuts → OpenCircle"
        | "يدير سطح المكتب لديك هذا الاختصار: غيّره من إعدادات النظام ← الاختصارات ← OpenCircle";
    k_managed_other: "Your desktop manages this shortcut: change it in its keyboard shortcut settings"
        | "يدير سطح المكتب لديك هذا الاختصار: غيّره من إعدادات اختصارات لوحة المفاتيح فيه";
    reading_count: "Reading text · {} of {} lines"
        | "جارٍ قراءة النص · {} من {} سطرًا";
    no_text: "No text found on this screen"
        | "لم يُعثر على نص في هذه الشاشة";
    md_read_arabic: "Read Arabic text"
        | "قراءة النص العربي";
    md_read_cyrillic: "Read Cyrillic text"
        | "قراءة النص السيريلي";
    md_read_cjk: "Read Chinese and Japanese text"
        | "قراءة النص الصيني والياباني";
    st_menu_file: "File"
        | "ملف";
    st_menu_edit: "Edit"
        | "تحرير";
    st_menu_view: "View"
        | "عرض";
    st_new_snip: "New snip"
        | "لقطة جديدة";
    st_save_as: "Save as…"
        | "حفظ باسم…";
    st_copy_picture: "Copy picture"
        | "نسخ الصورة";
    st_prefs: "Preferences…"
        | "التفضيلات…";
    st_shortcuts: "Keyboard shortcuts"
        | "اختصارات لوحة المفاتيح";
    st_close: "Close"
        | "إغلاق";
    st_cut: "Cut"
        | "قص";
    st_duplicate: "Duplicate"
        | "تكرار";
    st_delete: "Delete"
        | "حذف";
    st_forward: "Bring forward"
        | "إلى الأمام";
    st_backward: "Send backward"
        | "إلى الخلف";
    st_to_front: "Bring to front"
        | "إلى الواجهة";
    st_to_back: "Send to back"
        | "إلى الخلفية";
    st_actions_menu: "Actions"
        | "إجراءات";
    st_hide_steps: "Hide the Steps sidebar"
        | "إخفاء الشريط الجانبي للخطوات";
    st_pin_steps: "Keep open · the picture makes room"
        | "ابقِها مفتوحة · تفسح الصورة المجال";
    st_unpin_steps: "Unpin · slides over the picture"
        | "إلغاء التثبيت · تنزلق فوق الصورة";
    st_step_pictures: "Pictures…"
        | "صور…";
    st_step_paste: "Paste"
        | "لصق";
    st_step_this: "This picture"
        | "هذه الصورة";
    st_add_step: "Add step"
        | "إضافة خطوة";
    st_paste_step: "Paste as step"
        | "لصق كخطوة";
    st_position: "Position"
        | "الموضع";
    st_more: "More"
        | "المزيد";
    st_show_recordings: "Show recordings"
        | "إظهار التسجيلات";
    st_recent_pictures: "Recent pictures"
        | "الصور الأخيرة";
    st_opacity: "Opacity"
        | "العتمة";
    st_order: "Order"
        | "الترتيب";
    st_merge: "Merge into picture"
        | "دمج في الصورة";
    st_n_objects: "{} objects"
        | "{} كائنات";
    st_hint_select: "Click an object to edit it"
        | "انقر كائنًا لتحريره";
    st_sc_title: "Keyboard shortcuts"
        | "اختصارات لوحة المفاتيح";
    st_sc_copy: "Copy, cut, paste the selection"
        | "نسخ المحدد وقصه ولصقه";
    st_sc_whole: "Copy the whole picture"
        | "نسخ الصورة كاملة";
    st_sc_dup: "Duplicate, delete, select all"
        | "تكرار وحذف وتحديد الكل";
    st_sc_undo: "Undo, redo"
        | "تراجع وإعادة";
    st_sc_nudge: "Nudge 1 px, 10 px"
        | "تحريك 1 بكسل، 10 بكسل";
    st_sc_order: "Bring forward, send backward"
        | "إلى الأمام وإلى الخلف";
    st_ui_larger: "Interface larger"
        | "تكبير الواجهة";
    st_ui_smaller: "Interface smaller"
        | "تصغير الواجهة";
    st_ui_reset: "Interface size: reset"
        | "حجم الواجهة: إعادة";
    pf_grp_opening: "Opening"
        | "الفتح";
    pf_grp_sidebar: "Steps sidebar"
        | "الشريط الجانبي للخطوات";
    pf_grp_closing: "Closing"
        | "الإغلاق";
    pf_grp_theme: "Theme"
        | "السمة";
    pf_grp_where: "Where to save"
        | "مكان الحفظ";
    pf_grp_file: "The file"
        | "الملف";
    pf_grp_copy: "Copy"
        | "النسخ";
    pf_grp_paste: "Paste"
        | "اللصق";
    pf_grp_drag: "Dragging a picture out"
        | "سحب الصورة إلى الخارج";
    pf_grp_tools: "Tools"
        | "الأدوات";
    pf_grp_view: "View"
        | "العرض";
    pf_grp_commands: "Studio commands"
        | "أوامر الاستوديو";
    pf_grp_fixed: "Editing keys (fixed)"
        | "مفاتيح التحرير (ثابتة)";
    pf_sub_general: "How the Studio opens, closes and remembers your work."
        | "كيف يفتح الاستوديو ويُغلق ويتذكر عملك.";
    pf_sub_appearance: "The Studio's theme and the canvas behind the picture."
        | "سمة الاستوديو وخلفية اللوحة خلف الصورة.";
    pf_sub_saving: "Where pictures go and what file they become."
        | "أين تذهب الصور وبأي ملف تُحفظ.";
    pf_sub_copy: "What copy, paste and dragging a picture out do."
        | "ما تفعله أوامر النسخ واللصق وسحب الصورة.";
    pf_sub_editing: "Tools, snapping, zoom and the mouse wheel."
        | "الأدوات والالتصاق والتكبير وعجلة الفأرة.";
    pf_sub_shortcuts: "Click a key to change it; Esc stops."
        | "انقر مفتاحاً لتغييره؛ Esc للإيقاف.";
    pf_key_press: "Press the new keys…"
        | "اضغط المفاتيح الجديدة…";
    pf_key_none: "Not set"
        | "غير محدد";
    pf_key_taken: "{} is already used by {}"
        | "{} مستخدم بالفعل في {}";
    pf_key_fixed: "{} is a fixed editing key"
        | "{} مفتاح تحرير ثابت";
    pf_keys_reset_all: "Reset all keys"
        | "إعادة كل المفاتيح";
    pf_settings_tip: "Studio preferences"
        | "تفضيلات الاستوديو";
    st_sc_ui: "Interface size"
        | "حجم الواجهة";
    st_sc_zoom: "Zoom in, out, fit, 100 %"
        | "تكبير وتصغير وملاءمة و100 %";
    st_sc_file: "Open, save, save as"
        | "فتح وحفظ وحفظ باسم";
    st_sc_misc: "New snip, close, settings"
        | "لقطة جديدة وإغلاق وإعدادات";
    st_restore_title: "Restore your unsaved work?"
        | "استعادة عملك غير المحفوظ؟";
    st_restore_hint: "OpenCircle closed before this was saved."
        | "أُغلق OpenCircle قبل حفظ هذا.";
    st_restore: "Restore"
        | "استعادة";
    st_discard: "Discard"
        | "تجاهل";
    st_actual: "Actual size"
        | "الحجم الفعلي";
    nav_studio: "OpenCircle Studio"
        | "استوديو OpenCircle";
    ss_quick: "Quick widget"
        | "الأداة السريعة";
    ss_studio: "Studio"
        | "الاستوديو";
    ss_open_in: "Open pictures in"
        | "فتح الصور في";
    ss_open_in_d: "Where a picture opens after a snip"
        | "المكان الذي تُفتح فيه الصورة بعد اللقطة";
    ss_reopen: "Reopen the last picture on start"
        | "إعادة فتح آخر صورة عند البدء";
    ss_reopen_d: "The Studio opens with the picture you were editing"
        | "يفتح الاستوديو بالصورة التي كنت تعدّلها";
    ss_ask_unsaved: "Ask before closing with unsaved changes"
        | "السؤال قبل الإغلاق مع تغييرات غير محفوظة";
    ss_ask_unsaved_d: "Save, Don't save or Cancel"
        | "حفظ أو عدم الحفظ أو إلغاء";
    ss_keep: "Keep unsaved work if OpenCircle closes unexpectedly"
        | "الاحتفاظ بالعمل غير المحفوظ عند الإغلاق المفاجئ";
    ss_keep_d: "A private copy stays on this PC while a picture is unsaved. Restore or discard it at the next start"
        | "تبقى نسخة خاصة على هذا الجهاز ما دامت الصورة غير محفوظة. يمكنك استعادتها أو حذفها عند البدء التالي";
    ss_recent: "Recent files shown"
        | "الملفات الأخيرة المعروضة";
    ss_recent_d: "0 hides the list"
        | "القيمة 0 تخفي القائمة";
    ss_folder: "Save folder"
        | "مجلد الحفظ";
    ss_folder_d: "Set once in Capture, under Saving"
        | "يُضبط مرة واحدة في الالتقاط، ضمن الحفظ";
    ss_folder_open: "Open Capture"
        | "افتح الالتقاط";
    ss_name: "File name"
        | "اسم الملف";
    ss_name_d: "{date} and {time} are filled in when you save"
        | "يُملأ {date} و{time} عند الحفظ";
    ss_format: "Default format"
        | "الصيغة الافتراضية";
    ss_format_d: "The file Save writes"
        | "الملف الذي يكتبه الحفظ";
    ss_quality: "Quality"
        | "الجودة";
    ss_quality_d: "For JPEG; higher is larger"
        | "لصيغة JPEG؛ الأعلى أكبر حجما";
    ss_size: "Picture size"
        | "حجم الصورة";
    ss_size_d: "Same setting as in Snip"
        | "الإعداد نفسه الموجود في اللقطة";
    ss_ask_where: "Ask where to save every time"
        | "السؤال عن مكان الحفظ كل مرة";
    ss_ask_where_d: "Always show the Save dialog"
        | "عرض نافذة الحفظ دائما";
    ss_copy_path: "Copy the file path after saving"
        | "نسخ مسار الملف بعد الحفظ";
    ss_copy_path_d: "Paste it into a chat or a message"
        | "الصقه في محادثة أو رسالة";
    ss_ctrlc: "Ctrl+C with nothing selected copies the picture"
        | "Ctrl+C دون تحديد ينسخ الصورة";
    ss_ctrlc_d: "Ctrl+Shift+C always copies the whole picture"
        | "Ctrl+Shift+C ينسخ الصورة كاملة دائما";
    ss_paste_obj: "Pasted pictures stay movable objects"
        | "الصور الملصوقة تبقى عناصر قابلة للتحريك";
    ss_paste_obj_d: "Off merges a pasted picture into the picture at once"
        | "عند الإيقاف تُدمج الصورة الملصوقة فورا";
    ss_grow: "Grow the canvas past the edge"
        | "توسيع اللوحة خارج الحافة";
    ss_grow_d: "A pasted or moved object may reach beyond the picture"
        | "قد يتجاوز العنصر الملصوق أو المنقول حدود الصورة";
    ss_drag: "Drag-out file type"
        | "نوع الملف عند السحب للخارج";
    ss_drag_d: "The file made when you drag the picture to another app"
        | "الملف الناتج عند سحب الصورة إلى تطبيق آخر";
    ss_tool_styles: "Reset tool styles"
        | "إعادة ضبط أنماط الأدوات";
    ss_tool_styles_d: "Colours and sizes go back to the defaults"
        | "تعود الألوان والأحجام إلى الافتراضي";
    ss_tool_styles_done: "Tool styles are at the defaults"
        | "أنماط الأدوات على الوضع الافتراضي";
    ss_prefs: "Studio preferences"
        | "تفضيلات الاستوديو";
    ss_prefs_d: "Theme, saving, copy and paste, editing"
        | "السمة والحفظ والنسخ واللصق والتحرير";
    ss_prefs_open: "Open Studio preferences"
        | "فتح تفضيلات الاستوديو";
    pf_tab_saving: "Saving and export"
        | "الحفظ والتصدير";
    pf_tab_copy: "Copy and paste"
        | "النسخ واللصق";
    pf_tab_editing: "Editing"
        | "التحرير";
    pf_theme: "Theme"
        | "السمة";
    pf_ui_size_d: "Text and controls of the Studio window; also in the View menu"
        | "نصوص نافذة الاستوديو وعناصر التحكم فيها؛ وهي أيضاً في قائمة عرض";
    pf_theme_d: "Follow OpenCircle, or give the Studio its own theme"
        | "مثل OpenCircle، أو سمة خاصة بالاستوديو";
    pf_theme_follow: "Follow OpenCircle"
        | "مثل OpenCircle";
    pf_steps_side: "Steps sidebar side"
        | "جانب شريط الخطوات";
    pf_steps_side_d: "The tools stay on the other edge"
        | "تبقى الأدوات على الحافة الأخرى";
    pf_side_start: "Left"
        | "اليمين";
    pf_side_end: "Right"
        | "اليسار";
    pf_steps_start: "Show Steps when the Studio opens"
        | "إظهار الخطوات عند فتح الاستوديو";
    pf_steps_start_d: "Off keeps the sidebar closed until you open it"
        | "عند الإيقاف يبقى الشريط مغلقا حتى تفتحه";
    pf_start_screen: "Show the start screen"
        | "إظهار شاشة البداية";
    pf_start_screen_d: "Open, Paste and recent files when no picture is open"
        | "فتح ولصق والملفات الأخيرة عند عدم وجود صورة";
    pf_keys_note: "Your Snip key is in Settings > Shortcuts"
        | "مفتاح لقطة الشاشة في الإعدادات > الاختصارات";
    sn_studio_btn: "Open in OpenCircle Studio"
        | "فتح في OpenCircle Studio";
    sn_studio_hint: "Edit more in OpenCircle Studio"
        | "حرّر أكثر في OpenCircle Studio";
    mv_transition: "Transition"
        | "الانتقال";
    mv_tr_cut: "Cut"
        | "قطع";
    mv_tr_fade: "Crossfade"
        | "تلاشٍ";
    mv_tr_slide: "Slide"
        | "انزلاق";
    mv_tr_push: "Push"
        | "دفع";
    mv_tr_zoom: "Zoom"
        | "تكبير";
    mv_tr_wipe: "Wipe"
        | "مسح";
    mv_duration: "Transition length"
        | "مدة الانتقال";
    ss_snap: "Snap to edges and objects"
        | "الالتصاق بالحواف والعناصر";
    ss_snap_d: "Guides help you line things up"
        | "خطوط إرشاد تساعدك على المحاذاة";
    ss_grid: "Pixel grid at high zoom"
        | "شبكة البكسل عند التكبير";
    ss_grid_d: "Shows each pixel when zoomed in far"
        | "تُظهر كل بكسل عند التكبير الشديد";
    ss_bg: "Background around the picture"
        | "الخلفية حول الصورة";
    ss_bg_d: "What shows past the picture's edge"
        | "ما يظهر خلف حافة الصورة";
    ss_bg_theme: "Theme"
        | "السمة";
    ss_bg_check: "Checkerboard"
        | "رقعة الشطرنج";
    ss_bg_dark: "Dark"
        | "داكن";
    ss_bg_theme_d: "Calm, follows light or dark"
        | "هادئة، تتبع الفاتح أو الداكن";
    ss_bg_check_d: "Shows transparent areas"
        | "تُظهر المناطق الشفافة";
    ss_bg_dark_d: "Always dark, best for light pictures"
        | "داكنة دائمًا، الأفضل للصور الفاتحة";
    ss_png_d: "Sharp, larger files"
        | "حادة، ملفات أكبر";
    ss_jpeg_d: "Smaller files, set the quality"
        | "ملفات أصغر، اختر الجودة";
    ss_zoom: "Zoom on open"
        | "التكبير عند الفتح";
    ss_zoom_d: "How big a picture first shows"
        | "حجم الصورة عند الفتح";
    ss_zoom_fit: "Fit"
        | "ملاءمة";
    ss_zoom_100: "100 %"
        | "100 %";
    ss_wheel: "Mouse wheel"
        | "عجلة الفأرة";
    ss_wheel_d: "Ctrl+wheel does the other"
        | "Ctrl مع العجلة يفعل الآخر";
    ss_wheel_scroll: "Scrolls"
        | "تمرير";
    ss_wheel_zoom: "Zooms"
        | "تكبير";
    st_unsaved_picture: "Unsaved picture"
        | "صورة غير محفوظة";
    st_select_all: "Select all"
        | "تحديد الكل";
    st_lock_ratio: "Lock ratio"
        | "قفل النسبة";
    st_deselect: "Deselect"
        | "إلغاء التحديد";
    st_clear: "Clear"
        | "مسح";
    st_open_recent: "Open recent"
        | "فتح الأخيرة";
    st_arrange: "Arrange"
        | "ترتيب";
    st_snap: "Snap to edges and objects"
        | "الالتصاق بالحواف والكائنات";
    st_grid: "Pixel grid at high zoom"
        | "شبكة البكسل عند التكبير";
    st_untitled: "Untitled"
        | "بدون عنوان";
    st_ago_now: "just now"
        | "الآن";
    st_ago_min: "{} min ago"
        | "قبل {} د";
    st_ago_h: "{} h ago"
        | "قبل {} س";
    st_ago_d: "{} d ago"
        | "قبل {} ي";
    st_sc_sub: "Change them in Settings > Studio"
        | "غيّرها من الإعدادات > الاستوديو";
    st_sc_foot: "Ctrl+C copies the selected object; with nothing selected it copies the picture. Ctrl+Shift+C always copies the picture."
        | "Ctrl+C ينسخ العنصر المحدد؛ بلا تحديد ينسخ الصورة. Ctrl+Shift+C ينسخ الصورة دائمًا.";
    st_sc_edit: "Edit shortcuts…"
        | "تعديل الاختصارات…";
    st_sc_pan: "Pan the picture: hold, then drag"
        | "تحريك الصورة: اضغط مطولًا ثم اسحب";
    st_sc_steps: "Add to steps"
        | "إضافة إلى الخطوات";
    st_sc_g_tools: "Tools"
        | "الأدوات";
    st_sc_g_edit: "Editing"
        | "التحرير";
    st_sc_g_view: "View and files"
        | "العرض والملفات";
    st_later: "Later"
        | "لاحقًا";
    st_restore_failed: "This copy couldn't be restored. It is kept."
        | "تعذّرت استعادة هذه النسخة. تم الاحتفاظ بها.";
    st_grow_far: "The picture can't grow that far"
        | "لا يمكن توسيع الصورة إلى هذا الحد";
    st_grow_big: "The picture would get too large"
        | "ستصبح الصورة كبيرة جدًا";
    nav_ai_search: "AI and Search"
        | "الذكاء الاصطناعي والبحث";
    nav_extensions: "Extensions"
        | "الإضافات";
    pg_general: "Language, startup, saving and updates."
        | "اللغة والتشغيل والحفظ والتحديثات.";
    pg_appearance: "Themes, and the glow around your screen while OpenCircle is open."
        | "السمات، والتوهج حول شاشتك أثناء عمل OpenCircle.";
    pg_ai: "Search your screen in your browser, or ask an AI about what you circled."
        | "ابحث في شاشتك عبر المتصفح، أو اسأل ذكاءً اصطناعيًا عمّا أحطته بدائرة.";
    pg_extensions: "Optional tools you add only when you want them. Not added means nothing on disk and nothing running."
        | "أدوات اختيارية تضيفها عندما تريد. غير المُضافة لا تشغل مساحة ولا تعمل.";
    pg_about: "What OpenCircle is, who made it, and what it is built on."
        | "ما هو OpenCircle، ومن صنعه، وعلى ماذا يعتمد.";
    win_collapse: "Collapse"
        | "طي";
    win_search_most: "Most used"
        | "الأكثر استخدامًا";
    win_search_type: "Type to search every setting"
        | "اكتب للبحث في كل إعداد";
    win_search_count: "{} results"
        | "{} نتائج";
    ext_none_title: "No optional tools yet"
        | "لا أدوات اختيارية بعد";
    ext_none_desc: "Optional tools appear here when there are some to add. Nothing is installed or running until you add one."
        | "تظهر الأدوات الاختيارية هنا عندما يتوفر ما يمكن إضافته. لا شيء مثبّت أو يعمل حتى تضيف واحدة.";
    ext_tier_core: "Core"
        | "الأساسية";
    ext_tier_core_d: "always there"
        | "موجودة دائمًا";
    ext_tier_ext: "Extensions"
        | "الإضافات";
    ext_tier_ext_d: "added on demand"
        | "تُضاف عند الطلب";
    ext_tier_labs: "Labs"
        | "ميزات تجريبية";
    ext_tier_labs_d: "still experiments"
        | "ما زالت تجارب";
    gp_basics: "Basics"
        | "الأساسيات";
    gp_saving: "Saving"
        | "الحفظ";
    g_default_search_d: "Opens results in your browser"
        | "يفتح النتائج في متصفحك";
    g_default_ai_d: "Asks about what you selected"
        | "يسأل عمّا حدّدته";
    g_default_text_d: "Copies the text you selected"
        | "ينسخ النص الذي حدّدته";
    g_default_copy_d: "Copies the picture"
        | "ينسخ الصورة";
    pv_kept: "Kept on this PC"
        | "المحفوظ على هذا الجهاز";
    l_sec: "Selection"
        | "التحديد";
    l_sel_snap_d: "Snap: a rounded box with corners to drag"
        | "الالتصاق: مربع بزوايا مستديرة قابل للسحب";
    l_sel_drawn_d: "Keeps your own circle exactly as drawn"
        | "يُبقي دائرتك كما رسمتها تمامًا";
    t_auto_d: "Picks the best reader for the language on screen"
        | "يختار أفضل قارئ للغة المعروضة على الشاشة";
    t_fast_d: "Windows' own reader. The quickest"
        | "قارئ Windows نفسه. الأسرع";
    t_accurate_d: "PaddleOCR. Best on small or mixed text"
        | "PaddleOCR. الأفضل للنص الصغير أو المختلط";
    cap_snip_d: "Pictures, marked up"
        | "صور مع تدوين";
    cap_video_d: "Screen recordings"
        | "تسجيلات الشاشة";
    cap_audio_d: "Sound only"
        | "صوت فقط";
    cap_studio: "Studio"
        | "استوديو اللقطات";
    cap_studio_d: "The full editor"
        | "المحرر الكامل";
    cap_countdown_d: "Time to get ready before recording starts"
        | "وقت للاستعداد قبل بدء التسجيل";
    cap_mic: "Microphone at start"
        | "الميكروفون عند البدء";
    cap_mic_d: "You can mute it on the bar any time"
        | "يمكنك كتمه من الشريط في أي وقت";
    cap_pc: "PC sound at start"
        | "صوت الجهاز عند البدء";
    cap_pc_d: "Record what your PC plays"
        | "تسجيل ما يشغّله جهازك";
    cap_ptr: "Show mouse pointer"
        | "إظهار مؤشر الماوس";
    cap_ptr_d: "Draw the pointer into the video"
        | "رسم المؤشر في الفيديو";
    cap_res: "Resolution"
        | "الدقة";
    cap_res_d: "Lower sizes shrink the whole recording, nothing is cut off."
        | "الأحجام الأصغر تصغّر التسجيل بالكامل دون قصّ أي جزء.";
    cap_res_orig: "Original"
        | "الأصلي";
    cap_res_1080: "1080p"
        | "1080p";
    cap_res_720: "720p"
        | "720p";
    cap_fps: "Frame rate"
        | "معدل الإطارات";
    cap_fps_d: "Higher is sharper and makes a bigger file"
        | "الأعلى أوضح ويعطي ملفًا أكبر";
    cap_border_gnome: "The recording border isn't shown on Wayland desktops."
        | "لا يظهر إطار التسجيل على أسطح مكتب Wayland.";

    cap_fps_15: "15 fps"
        | "15 fps";
    cap_fps_30: "30 fps"
        | "30 fps";
    cap_fps_60: "60 fps"
        | "60 fps";
    cap_quality: "Quality"
        | "الجودة";
    cap_quality_d: "Balances sharpness and file size"
        | "يوازن بين الوضوح وحجم الملف";
    cap_quality_std: "Standard"
        | "عادية";
    cap_quality_high: "High"
        | "عالية";
    cap_quality_small: "Small"
        | "صغيرة";
    cap_devices: "Sound devices"
        | "أجهزة الصوت";
    cap_mic_device: "Microphone device"
        | "جهاز الميكروفون";
    cap_mic_device_d: "Used by Video and Audio"
        | "يستخدمه الفيديو والصوت";
    cap_default_mic: "Default microphone"
        | "الميكروفون الافتراضي";
    cap_pictures: "Pictures folder"
        | "مجلد الصور";
    cap_pictures_d: "Where pictures are saved"
        | "أين تُحفظ الصور";
    cap_videos: "Videos folder"
        | "مجلد الفيديو";
    cap_videos_d: "Where videos are saved"
        | "أين يُحفظ الفيديو";
    cap_audios: "Audio folder"
        | "مجلد الصوت";
    cap_audios_d: "Where audio recordings are saved"
        | "أين تُحفظ التسجيلات الصوتية";
    sn_capture: "Capture"
        | "الالتقاط";
    sn_picture: "Picture"
        | "الصورة";
    sn_mode_picture: "Picture"
        | "صورة";
    sn_capture_back: "Back to the main bar"
        | "العودة إلى الشريط الرئيسي";
    sn_mode_video: "Video"
        | "فيديو";
    sn_mode_audio: "Audio"
        | "صوت";
    ss_after_d: "Where a picture opens once you have picked an area"
        | "أين تُفتح الصورة بعد اختيار منطقة";
    c_see_how: "See how it works"
        | "شاهد كيف يعمل";
    sec_answers: "Answers"
        | "الإجابات";
    sec_chat: "Chat"
        | "المحادثة";
    ai_c_browser_d: "Opens Google AI Mode in your browser. No key, no setup."
        | "يفتح Google AI Mode في متصفحك. دون مفتاح ودون إعداد.";
    ai_c_or: "OpenRouter account"
        | "حساب OpenRouter";
    ai_c_or_d: "Sign in once in your browser. A chat you can pin above your apps."
        | "سجّل الدخول مرة واحدة في متصفحك. محادثة يمكنك تثبيتها فوق تطبيقاتك.";
    ai_c_own: "Your own provider and key"
        | "مزوّدك ومفتاحك";
    ai_c_own_d: "OpenAI, Anthropic, Gemini, a local model or any server you name."
        | "OpenAI أو Anthropic أو Gemini أو نموذج محلي أو أي خادم تحدده.";
    sec_languages: "Languages"
        | "اللغات";
    sec_models: "Offline models"
        | "النماذج دون اتصال";
    sec_games: "Games"
        | "الألعاب";
    tr_c_local_d: "The fastest. No key, and nothing leaves your PC."
        | "الأسرع. دون مفتاح ولا يغادر شيء حاسوبك.";
    tr_c_ai_d: "Your AI provider. Reads more naturally, can be slower."
        | "مزوّد الذكاء الاصطناعي لديك. أسلوبه أطبع وقد يكون أبطأ.";
    tr_c_online_d: "Free web translator. Needs internet; only the text is sent."
        | "مترجم ويب مجاني. يحتاج إنترنت ويُرسل النص فقط.";
    sec_theme: "Theme"
        | "السمة";
    sec_border: "Screen border"
        | "حافة الشاشة";
    sec_motion: "Motion"
        | "الحركة";
    ap_mode: "Mode"
        | "الوضع";
    ap_mode_d: "Light, dark, or follow your system. With System you pick a theme for each."
        | "فاتح أو داكن أو يتبع نظامك. مع «النظام» تختار سمة لكل وضع.";
    ap_light: "Light"
        | "فاتح";
    ap_light_d: "Always light"
        | "فاتح دائمًا";
    ap_dark: "Dark"
        | "داكن";
    ap_dark_d: "Always dark"
        | "داكن دائمًا";
    ap_system: "System"
        | "النظام";
    ap_system_d: "Follows your system"
        | "يتبع نظامك";
    ap_colour: "Colour theme"
        | "سمة الألوان";
    ap_colour_d: "One theme for light, one for dark. The Settings window and every floating widget use them."
        | "سمة للوضع الفاتح وأخرى للداكن. تستخدمها نافذة الإعدادات وكل عنصر عائم.";
    ap_when_light: "When it is light"
        | "عندما يكون الوضع فاتحًا";
    ap_when_dark: "When it is dark"
        | "عندما يكون الوضع داكنًا";
    st_opening: "Opening"
        | "الفتح";
    rec_pause: "Pause"
        | "إيقاف مؤقت";
    rec_resume: "Resume"
        | "استئناف";
    rec_stop: "Stop and save"
        | "إيقاف وحفظ";
    rec_discard: "Discard recording"
        | "تجاهل التسجيل";
    rec_mic: "Microphone"
        | "الميكروفون";
    rec_mic_muted: "Mic muted"
        | "الميكروفون مكتوم";
    rec_fps: "fps"
        | "إطار/ث";
    rec_mic_pick: "Choose the microphone"
        | "اختر الميكروفون";
    rec_sound: "Sound from your PC"
        | "صوت الجهاز";
    rec_hide: "Hide in the recording"
        | "إخفاء في التسجيل";
    rec_hide_area: "Hide an area"
        | "إخفاء منطقة";
    rec_hide_app: "Hide an app"
        | "إخفاء تطبيق";
    rec_hide_clear: "Show everything again"
        | "إظهار كل شيء من جديد";
    rec_off: "Off"
        | "إيقاف";
    sn_capture_go: "Capture"
        | "التقاط";
    rec_record: "Record"
        | "تسجيل";
    rec_cancel: "Cancel"
        | "إلغاء";
    rec_err_mic: "No microphone found"
        | "لم يُعثر على ميكروفون";
    rec_err_mic_d: "Computer sound still works. Record without a microphone, or plug one in and try again."
        | "صوت الجهاز ما زال يعمل. سجّل بدون ميكروفون، أو وصّل واحدًا وحاول مرة أخرى.";
    rec_err_mic_fix: "Record without microphone"
        | "سجّل بدون ميكروفون";
    rec_try_again: "Try again"
        | "حاول مرة أخرى";
    rec_err_encoder: "Recording could not start"
        | "تعذّر بدء التسجيل";
    rec_err_encoder_d: "The recorder did not start on this PC. Try again, or restart OpenCircle."
        | "لم يبدأ المسجّل على هذا الجهاز. حاول مرة أخرى أو أعد تشغيل OpenCircle.";
    rec_err_pipewire: "Screen recording needs GStreamer's PipeWire plugin (gstreamer1.0-pipewire); install it, then restart OpenCircle."
        | "تسجيل الشاشة يحتاج إلى إضافة PipeWire لـ GStreamer (gstreamer1.0-pipewire)؛ ثبّتها ثم أعد تشغيل OpenCircle.";
    rec_err_write: "The recording could not be written"
        | "تعذّرت كتابة التسجيل";
    rec_err_write_d: "What was recorded before is kept. Check the disk, then record again."
        | "ما سُجّل قبل ذلك محفوظ. تحقق من القرص ثم سجّل مرة أخرى.";
    rec_err_write_keep: "Save what was recorded"
        | "احفظ ما سُجّل";
    rec_save_failed: "The recording could not be saved. It is kept: press Save to try again."
        | "تعذّر حفظ التسجيل. هو محفوظ: اضغط حفظ للمحاولة مرة أخرى.";
    rec_err_disk: "Not enough disk space"
        | "لا توجد مساحة كافية على القرص";
    rec_err_disk_d: "Nothing was recorded. Recording needs 2 GB free on {}: free some space there, then try again."
        | "لم يُسجَّل شيء. يحتاج التسجيل إلى 2 غيغابايت فارغة على {}: أخلِ بعض المساحة هناك ثم حاول مرة أخرى.";
    rec_err_folder: "The recording folder could not be used"
        | "تعذّر استخدام مجلد التسجيل";
    rec_err_folder_d: "Nothing was recorded. Check that {} can be written to, then try again."
        | "لم يُسجَّل شيء. تحقق من إمكانية الكتابة على {} ثم حاول مرة أخرى.";
    trim_len_unknown: "Length not known yet"
        | "الطول غير معروف بعد";
    rec_move_busy: "The recording is still being saved. Wait for it."
        | "ما زال التسجيل قيد الحفظ. انتظر حتى ينتهي.";
    rec_err_gst: "Install your system's GStreamer video plugins, then try again."
        | "ثبّت إضافات GStreamer للفيديو في نظامك ثم حاول مرة أخرى.";
    rec_one_screen: "The area spans two screens: only the screen with the larger part is recorded."
        | "المنطقة تمتد على شاشتين: تُسجَّل الشاشة التي تحوي الجزء الأكبر منها فقط.";
    rec_err_refused: "Your desktop said no"
        | "رفض سطح المكتب الطلب";
    rec_err_refused_d: "Nothing was recorded. Try again and allow screen sharing when the desktop asks."
        | "لم يُسجَّل شيء. حاول مرة أخرى واسمح بمشاركة الشاشة عندما يسأل سطح المكتب.";
    rec_err_noanswer: "The desktop did not answer the screen share"
        | "لم يردّ سطح المكتب على مشاركة الشاشة";
    rec_err_noanswer_d: "Nothing was recorded. Try again and answer the desktop's sharing dialog sooner."
        | "لم يُسجَّل شيء. حاول مرة أخرى وأجب عن نافذة المشاركة في سطح المكتب أسرع.";
    rec_copy: "Copy"
        | "نسخ";
    rec_save: "Save"
        | "حفظ";
    rec_open_with: "Open with…"
        | "فتح باستخدام…";
    rec_mic_silent_h: "OpenCircle can't hear your microphone"
        | "لا يستطيع OpenCircle سماع الميكروفون";
    rec_mic_silent_d: "No sound is coming from your microphone. Check that it is not muted and that microphone access is allowed."
        | "لا يصل صوت من الميكروفون. تأكّد من أنه غير مكتوم وأن إذن الميكروفون مفعّل.";
    rec_mic_settings: "Microphone settings"
        | "إعدادات الميكروفون";
    rec_mic_silent_dismiss: "Dismiss"
        | "إغلاق";
    rec_sound_toggle: "Record PC sound"
        | "تسجيل صوت الجهاز";
    rec_options: "Recording options"
        | "خيارات التسجيل";
    rec_fps_h: "Frame rate"
        | "معدل الإطارات";
    rec_cursor: "Show cursor"
        | "إظهار المؤشر";
    rec_countdown: "Countdown"
        | "العد التنازلي";
    rec_countdown_3s: "3 seconds"
        | "3 ثوانٍ";
    rec_countdown_5s: "5 seconds"
        | "5 ثوانٍ";
    rec_countdown_10s: "10 seconds"
        | "10 ثوانٍ";
    rec_on: "On"
        | "مفعّل";
    g_rec_save_on_stop: "Save recordings when they stop"
        | "حفظ التسجيلات عند إيقافها";
    g_rec_save_on_stop_d: "Save video to Videos/OpenCircle and audio to Music/OpenCircle automatically on Stop"
        | "حفظ الفيديو في Videos/OpenCircle والصوت في Music/OpenCircle تلقائيًا عند الإيقاف";
    rec_saved_in: "Saved to {}"
        | "تم الحفظ في {}";
    rec_show_folder: "Show in folder"
        | "إظهار في المجلد";
    rec_delete: "Delete"
        | "حذف";
    rec_play: "Play"
        | "تشغيل";
    rec_play_failed: "The recording could not be played here."
        | "تعذّر تشغيل التسجيل هنا.";
    rec_copied: "Copied"
        | "تم النسخ";
    rec_close: "Close"
        | "إغلاق";
    rec_not_saved_btn: "Not saved · Save"
        | "غير محفوظ · حفظ";
    win_t_record: "OpenCircle recording"
        | "تسجيل OpenCircle";
    rec_mute: "Mute microphone"
        | "كتم الميكروفون";
    rec_unmute: "Unmute microphone"
        | "إلغاء كتم الميكروفون";
    ap_themes_n: "{} themes"
        | "{} سمات";
    t_read_lang: "Reading language"
        | "لغة القراءة";
    t_read_lang_d: "Other scripts use a reader that downloads the first time you need it"
        | "تستخدم اللغات الأخرى قارئًا يُنزَّل عند أول حاجة إليه";
    tr_m_ok: "Up to date"
        | "محدّث";
    tr_m_old: "Older version"
        | "إصدار أقدم";
    tr_m_update: "Update"
        | "تحديث";
    tr_m_stopped: "Stopped"
        | "متوقف";
    tr_m_add: "Add a language pair"
        | "إضافة زوج لغات";
    tr_m_get: "Download"
        | "تنزيل";
    tr_m_none: "No offline language pairs installed yet."
        | "لا توجد أزواج لغات مثبتة بعد.";
    tr_pair_meta: "{} → {} · {} MB"
        | "{} → {} · {} م.ب";
    gl_note: "Glossaries show up only on a game screen, as a button on the translate pill. They never apply in a browser or a normal app."
        | "تظهر القواميس على شاشة اللعبة فقط، كزر في شريط الترجمة. ولا تُطبَّق في المتصفح أو التطبيقات العادية.";
    c_hide_demo: "Hide the demo"
        | "إخفاء العرض";
    c_how_it_works: "How it works"
        | "كيف يعمل";
    c_replay: "Replay"
        | "إعادة";
    c_clip_of: "{} of {}"
        | "{} من {}";
    c_demo_note: "Plays once when opened, then rests on the last frame. A still picture if you reduce motion."
        | "يُعرض مرة عند الفتح ثم يتوقف عند اللقطة الأخيرة. صورة ثابتة إن قلّلت الحركة.";
    c_bigger: "Bigger"
        | "تكبير";
    c_rm_still: "Reduced motion: still picture"
        | "الحركة المخفّضة: صورة ثابتة";
    trim_eyebrow: "Trim"
        | "قص";
    trim_video_title: "Trim recording"
        | "قص التسجيل";
    trim_audio_title: "Trim audio"
        | "قص التسجيل الصوتي";
    trim_video_kind: "Recording"
        | "تسجيل";
    trim_audio_kind: "Audio recording"
        | "تسجيل صوتي";
    trim_start: "Start"
        | "البداية";
    trim_end: "End"
        | "النهاية";
    trim_keeping: "Keeping"
        | "سيُحفظ";
    trim_of: "of"
        | "من";
    trim_save_copy: "Save as copy"
        | "حفظ كنسخة";
    trim_save: "Save trimmed"
        | "حفظ بعد القص";
    trim_saving: "Saving the trimmed recording…"
        | "جارٍ حفظ التسجيل المقصوص…";
    trim_stop: "Stop"
        | "إيقاف";
    trim_saved: "Saved"
        | "تم الحفظ";
    rec_err_h264: "Playing or trimming videos needs an H.264 decoder for GStreamer, e.g. gstreamer1.0-libav; install it, then restart OpenCircle."
        | "تشغيل الفيديو أو قصّه يحتاج إلى مفكّك H.264 لـ GStreamer، مثل gstreamer1.0-libav؛ ثبّته ثم أعد تشغيل OpenCircle.";
    trim_failed: "The trimmed recording could not be saved. The original is kept."
        | "تعذّر حفظ التسجيل المقصوص. بقي الملف الأصلي كما هو.";
    export_more: "More ways to save"
        | "طرق حفظ أخرى";
    export_mp4: "Save as MP4"
        | "حفظ بصيغة MP4";
    export_no_sound: "Save without sound"
        | "حفظ بدون صوت";
    export_gif: "Save as GIF"
        | "حفظ بصيغة GIF";
    export_sound_only: "Save sound only"
        | "حفظ الصوت فقط";
    export_exact: "Exact cut (slower)"
        | "قص دقيق (أبطأ)";
    export_gif_long: "Long clips make large GIFs"
        | "المقاطع الطويلة تعطي ملفات GIF كبيرة";
    export_gif_too_long: "A GIF can be at most 60 seconds. Trim the clip first."
        | "أقصى مدة لملف GIF هي 60 ثانية. قصّ المقطع أولاً.";
    export_saving: "Saving…"
        | "جارٍ الحفظ…";
    export_busy: "Another save is running. Wait for it or stop it first."
        | "هناك عملية حفظ أخرى جارية. انتظرها أو أوقفها أولاً.";
    export_failed: "The file could not be saved. The recording is kept."
        | "تعذّر حفظ الملف. بقي التسجيل كما هو.";
}
