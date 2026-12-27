//! The countries whose holidays can be shown.
//!
//! They come from the public calendars of Google. Every id here was asked for once and answered.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Country {
    /// Two letters of ISO 3166.
    pub code: &'static str,
    /// What the calendar is called there.
    id: &'static str,
    pub english: &'static str,
    pub russian: &'static str,
    /// Other names that somebody could look for.
    also: &'static str,
}

const fn country(
    code: &'static str,
    id: &'static str,
    english: &'static str,
    russian: &'static str,
    also: &'static str,
) -> Country {
    Country { code, id, english, russian, also }
}

impl Country {
    pub fn name(&self, russian: bool) -> &'static str {
        if russian { self.russian } else { self.english }
    }

    /// Where its holidays are. The names of the days are in Russian or in English.
    pub fn address(&self, russian: bool) -> String {
        let language = if russian { "ru" } else { "en" };
        format!(
            "https://calendar.google.com/calendar/ical/{language}.{}\
             %23holiday%40group.v.calendar.google.com/public/basic.ics",
            self.id
        )
    }
}

pub fn find(code: &str) -> Option<&'static Country> {
    COUNTRIES.iter().find(|country| country.code == code)
}

/// The countries that fit what was typed, the ones that are called so first.
pub fn search(text: &str, russian: bool) -> Vec<&'static Country> {
    let text = simple(text.trim());
    if text.is_empty() {
        return Vec::new();
    }
    let place = |country: &'static Country| {
        let own = simple(country.name(russian));
        let other = simple(country.name(!russian));
        let begins = |name: &str| {
            name.split([' ', '-']).any(|word| word.starts_with(&text)) || name.starts_with(&text)
        };
        let known_as = country.also.split(' ').any(|word| word == text);
        if own == text || country.code == text || known_as {
            Some((0, country))
        } else if own.starts_with(&text) {
            Some((1, country))
        } else if begins(&own) {
            Some((2, country))
        } else if begins(&other) || begins(country.also) {
            Some((3, country))
        } else {
            own.contains(&text).then_some((4, country))
        }
    };
    let mut found: Vec<_> = COUNTRIES.iter().filter_map(place).collect();
    found.sort_by_key(|(place, country)| (*place, simple(country.name(russian))));
    found.into_iter().map(|(_, country)| country).collect()
}

/// Small letters without marks, so "Côte" is found as people type it.
fn simple(name: &str) -> String {
    let letter = |letter: char| match letter {
        'ё' => 'е',
        'å' | 'ã' | 'á' => 'a',
        'é' => 'e',
        'í' => 'i',
        'ô' | 'ó' => 'o',
        'ü' => 'u',
        'ç' => 'c',
        other => other,
    };
    name.to_lowercase().chars().map(letter).collect()
}

/// In the order of their English names.
#[rustfmt::skip]
pub const COUNTRIES: &[Country] = &[
    country("af", "af", "Afghanistan", "Афганистан", ""),
    country("ax", "ax", "Åland Islands", "Аландские острова", ""),
    country("al", "al", "Albania", "Албания", ""),
    country("dz", "dz", "Algeria", "Алжир", ""),
    country("as", "as", "American Samoa", "Американское Самоа", ""),
    country("ad", "ad", "Andorra", "Андорра", ""),
    country("ao", "ao", "Angola", "Ангола", ""),
    country("ai", "ai", "Anguilla", "Ангилья", ""),
    country("aq", "aq", "Antarctica", "Антарктида", ""),
    country("ag", "ag", "Antigua and Barbuda", "Антигуа и Барбуда", ""),
    country("ar", "ar", "Argentina", "Аргентина", ""),
    country("am", "am", "Armenia", "Армения", ""),
    country("aw", "aw", "Aruba", "Аруба", ""),
    country("au", "australian", "Australia", "Австралия", ""),
    country("at", "austrian", "Austria", "Австрия", ""),
    country("az", "az", "Azerbaijan", "Азербайджан", ""),
    country("bs", "bs", "Bahamas", "Багамы", "багамские острова"),
    country("bh", "bh", "Bahrain", "Бахрейн", ""),
    country("bd", "bd", "Bangladesh", "Бангладеш", ""),
    country("bb", "bb", "Barbados", "Барбадос", ""),
    country("by", "by", "Belarus", "Беларусь", "белоруссия"),
    country("be", "be", "Belgium", "Бельгия", ""),
    country("bz", "bz", "Belize", "Белиз", ""),
    country("bj", "bj", "Benin", "Бенин", ""),
    country("bm", "bm", "Bermuda", "Бермуды", "бермудские острова"),
    country("bt", "bt", "Bhutan", "Бутан", ""),
    country("bo", "bo", "Bolivia", "Боливия", ""),
    country("ba", "ba", "Bosnia and Herzegovina", "Босния и Герцеговина", ""),
    country("bw", "bw", "Botswana", "Ботсвана", ""),
    country("br", "brazilian", "Brazil", "Бразилия", ""),
    country("vg", "vg", "British Virgin Islands", "Британские Виргинские острова", ""),
    country("bn", "bn", "Brunei", "Бруней", ""),
    country("bg", "bulgarian", "Bulgaria", "Болгария", ""),
    country("bf", "bf", "Burkina Faso", "Буркина-Фасо", ""),
    country("bi", "bi", "Burundi", "Бурунди", ""),
    country("kh", "kh", "Cambodia", "Камбоджа", ""),
    country("cm", "cm", "Cameroon", "Камерун", ""),
    country("ca", "canadian", "Canada", "Канада", ""),
    country("cv", "cv", "Cape Verde", "Кабо-Верде", "cabo verde"),
    country("bq", "bq", "Caribbean Netherlands", "Карибские Нидерланды", ""),
    country("ky", "ky", "Cayman Islands", "Каймановы острова", ""),
    country("cf", "cf", "Central African Republic", "ЦАР", "центральноафриканская республика"),
    country("td", "td", "Chad", "Чад", ""),
    country("cl", "cl", "Chile", "Чили", ""),
    country("cn", "china", "China", "Китай", ""),
    country("cx", "cx", "Christmas Island", "Остров Рождества", ""),
    country("cc", "cc", "Cocos Islands", "Кокосовые острова", ""),
    country("co", "co", "Colombia", "Колумбия", ""),
    country("km", "km", "Comoros", "Коморы", ""),
    country("cg", "cg", "Congo, Brazzaville", "Конго, Браззавиль", ""),
    country("cd", "cd", "Congo, Kinshasa", "Конго, Киншаса", ""),
    country("ck", "ck", "Cook Islands", "Острова Кука", ""),
    country("cr", "cr", "Costa Rica", "Коста-Рика", ""),
    country("hr", "croatian", "Croatia", "Хорватия", ""),
    country("cu", "cu", "Cuba", "Куба", ""),
    country("cw", "cw", "Curaçao", "Кюрасао", ""),
    country("cy", "cy", "Cyprus", "Кипр", ""),
    country("cz", "czech", "Czechia", "Чехия", "czech republic"),
    country("ci", "ci", "Côte d'Ivoire", "Кот-д'Ивуар", "ivory coast"),
    country("dk", "danish", "Denmark", "Дания", ""),
    country("dj", "dj", "Djibouti", "Джибути", ""),
    country("dm", "dm", "Dominica", "Доминика", ""),
    country("do", "do", "Dominican Republic", "Доминикана", "доминиканская республика"),
    country("ec", "ec", "Ecuador", "Эквадор", ""),
    country("eg", "eg", "Egypt", "Египет", ""),
    country("sv", "sv", "El Salvador", "Сальвадор", ""),
    country("gq", "gq", "Equatorial Guinea", "Экваториальная Гвинея", ""),
    country("er", "er", "Eritrea", "Эритрея", ""),
    country("ee", "ee", "Estonia", "Эстония", ""),
    country("sz", "sz", "Eswatini", "Эсватини", "swaziland свазиленд"),
    country("et", "et", "Ethiopia", "Эфиопия", ""),
    country("fk", "fk", "Falkland Islands", "Фолклендские острова", ""),
    country("fo", "fo", "Faroe Islands", "Фарерские острова", ""),
    country("fj", "fj", "Fiji", "Фиджи", ""),
    country("fi", "finnish", "Finland", "Финляндия", ""),
    country("fr", "french", "France", "Франция", ""),
    country("gf", "gf", "French Guiana", "Французская Гвиана", ""),
    country("pf", "pf", "French Polynesia", "Французская Полинезия", ""),
    country("ga", "ga", "Gabon", "Габон", ""),
    country("gm", "gm", "Gambia", "Гамбия", ""),
    country("ge", "ge", "Georgia", "Грузия", ""),
    country("de", "german", "Germany", "Германия", ""),
    country("gh", "gh", "Ghana", "Гана", ""),
    country("gi", "gi", "Gibraltar", "Гибралтар", ""),
    country("gr", "greek", "Greece", "Греция", ""),
    country("gl", "gl", "Greenland", "Гренландия", ""),
    country("gd", "gd", "Grenada", "Гренада", ""),
    country("gp", "gp", "Guadeloupe", "Гваделупа", ""),
    country("gu", "gu", "Guam", "Гуам", ""),
    country("gt", "gt", "Guatemala", "Гватемала", ""),
    country("gg", "gg", "Guernsey", "Гернси", ""),
    country("gn", "gn", "Guinea", "Гвинея", ""),
    country("gw", "gw", "Guinea-Bissau", "Гвинея-Бисау", ""),
    country("gy", "gy", "Guyana", "Гайана", ""),
    country("ht", "ht", "Haiti", "Гаити", ""),
    country("hn", "hn", "Honduras", "Гондурас", ""),
    country("hk", "hong_kong", "Hong Kong", "Гонконг", ""),
    country("hu", "hungarian", "Hungary", "Венгрия", ""),
    country("is", "is", "Iceland", "Исландия", ""),
    country("in", "indian", "India", "Индия", ""),
    country("id", "indonesian", "Indonesia", "Индонезия", "bali бали"),
    country("ir", "ir", "Iran", "Иран", ""),
    country("iq", "iq", "Iraq", "Ирак", ""),
    country("ie", "irish", "Ireland", "Ирландия", ""),
    country("im", "im", "Isle of Man", "Остров Мэн", ""),
    country("il", "jewish", "Israel", "Израиль", ""),
    country("it", "italian", "Italy", "Италия", ""),
    country("jm", "jm", "Jamaica", "Ямайка", ""),
    country("jp", "japanese", "Japan", "Япония", ""),
    country("je", "je", "Jersey", "Джерси", ""),
    country("jo", "jo", "Jordan", "Иордания", ""),
    country("kz", "kz", "Kazakhstan", "Казахстан", ""),
    country("ke", "ke", "Kenya", "Кения", ""),
    country("ki", "ki", "Kiribati", "Кирибати", ""),
    country("xk", "xk", "Kosovo", "Косово", ""),
    country("kw", "kw", "Kuwait", "Кувейт", ""),
    country("kg", "kg", "Kyrgyzstan", "Кыргызстан", "киргизия"),
    country("la", "la", "Laos", "Лаос", ""),
    country("lv", "latvian", "Latvia", "Латвия", ""),
    country("lb", "lb", "Lebanon", "Ливан", ""),
    country("ls", "ls", "Lesotho", "Лесото", ""),
    country("lr", "lr", "Liberia", "Либерия", ""),
    country("ly", "ly", "Libya", "Ливия", ""),
    country("li", "li", "Liechtenstein", "Лихтенштейн", ""),
    country("lt", "lithuanian", "Lithuania", "Литва", ""),
    country("lu", "lu", "Luxembourg", "Люксембург", ""),
    country("mo", "mo", "Macao", "Макао", "macau"),
    country("mg", "mg", "Madagascar", "Мадагаскар", ""),
    country("mw", "mw", "Malawi", "Малави", ""),
    country("my", "malaysia", "Malaysia", "Малайзия", ""),
    country("mv", "mv", "Maldives", "Мальдивы", ""),
    country("ml", "ml", "Mali", "Мали", ""),
    country("mt", "mt", "Malta", "Мальта", ""),
    country("mh", "mh", "Marshall Islands", "Маршалловы острова", ""),
    country("mq", "mq", "Martinique", "Мартиника", ""),
    country("mr", "mr", "Mauritania", "Мавритания", ""),
    country("mu", "mu", "Mauritius", "Маврикий", ""),
    country("yt", "yt", "Mayotte", "Майотта", ""),
    country("mx", "mexican", "Mexico", "Мексика", ""),
    country("fm", "fm", "Micronesia", "Микронезия", ""),
    country("md", "md", "Moldova", "Молдова", "молдавия"),
    country("mc", "mc", "Monaco", "Монако", ""),
    country("mn", "mn", "Mongolia", "Монголия", ""),
    country("me", "me", "Montenegro", "Черногория", ""),
    country("ms", "ms", "Montserrat", "Монтсеррат", ""),
    country("ma", "ma", "Morocco", "Марокко", ""),
    country("mz", "mz", "Mozambique", "Мозамбик", ""),
    country("mm", "mm", "Myanmar", "Мьянма", "burma бирма"),
    country("na", "na", "Namibia", "Намибия", ""),
    country("nr", "nr", "Nauru", "Науру", ""),
    country("np", "np", "Nepal", "Непал", ""),
    country("nl", "dutch", "Netherlands", "Нидерланды", "holland голландия"),
    country("nc", "nc", "New Caledonia", "Новая Каледония", ""),
    country("nz", "new_zealand", "New Zealand", "Новая Зеландия", ""),
    country("ni", "ni", "Nicaragua", "Никарагуа", ""),
    country("ne", "ne", "Niger", "Нигер", ""),
    country("ng", "ng", "Nigeria", "Нигерия", ""),
    country("nu", "nu", "Niue", "Ниуэ", ""),
    country("nf", "nf", "Norfolk Island", "Остров Норфолк", ""),
    country("kp", "kp", "North Korea", "Северная Корея", "korea корея dprk кндр"),
    country("mk", "mk", "North Macedonia", "Северная Македония", "macedonia"),
    country("mp", "mp", "Northern Mariana Islands", "Северные Марианские острова", ""),
    country("no", "norwegian", "Norway", "Норвегия", ""),
    country("om", "om", "Oman", "Оман", ""),
    country("pk", "pk", "Pakistan", "Пакистан", ""),
    country("pw", "pw", "Palau", "Палау", ""),
    country("ps", "ps", "Palestine", "Палестина", ""),
    country("pa", "pa", "Panama", "Панама", ""),
    country("pg", "pg", "Papua New Guinea", "Папуа-Новая Гвинея", ""),
    country("py", "py", "Paraguay", "Парагвай", ""),
    country("pe", "pe", "Peru", "Перу", ""),
    country("ph", "philippines", "Philippines", "Филиппины", ""),
    country("pn", "pn", "Pitcairn Islands", "Острова Питкэрн", ""),
    country("pl", "polish", "Poland", "Польша", ""),
    country("pt", "portuguese", "Portugal", "Португалия", ""),
    country("pr", "pr", "Puerto Rico", "Пуэрто-Рико", ""),
    country("qa", "qa", "Qatar", "Катар", ""),
    country("ro", "romanian", "Romania", "Румыния", ""),
    country("ru", "russian", "Russia", "Россия", ""),
    country("rw", "rw", "Rwanda", "Руанда", ""),
    country("re", "re", "Réunion", "Реюньон", ""),
    country("bl", "bl", "Saint Barthélemy", "Сен-Бартелеми", ""),
    country("sh", "sh", "Saint Helena", "Остров Святой Елены", ""),
    country("kn", "kn", "Saint Kitts and Nevis", "Сент-Китс и Невис", ""),
    country("lc", "lc", "Saint Lucia", "Сент-Люсия", ""),
    country("mf", "mf", "Saint Martin", "Сен-Мартен", ""),
    country("pm", "pm", "Saint Pierre and Miquelon", "Сен-Пьер и Микелон", ""),
    country("vc", "vc", "Saint Vincent and the Grenadines", "Сент-Винсент и Гренадины", ""),
    country("ws", "ws", "Samoa", "Самоа", ""),
    country("sm", "sm", "San Marino", "Сан-Марино", ""),
    country("sa", "saudiarabian", "Saudi Arabia", "Саудовская Аравия", ""),
    country("sn", "sn", "Senegal", "Сенегал", ""),
    country("rs", "rs", "Serbia", "Сербия", ""),
    country("sc", "sc", "Seychelles", "Сейшелы", "сейшельские острова"),
    country("sl", "sl", "Sierra Leone", "Сьерра-Леоне", ""),
    country("sg", "singapore", "Singapore", "Сингапур", ""),
    country("sx", "sx", "Sint Maarten", "Синт-Мартен", ""),
    country("sk", "slovak", "Slovakia", "Словакия", ""),
    country("si", "slovenian", "Slovenia", "Словения", ""),
    country("sb", "sb", "Solomon Islands", "Соломоновы острова", ""),
    country("so", "so", "Somalia", "Сомали", ""),
    country("za", "sa", "South Africa", "ЮАР", "южная африка"),
    country("kr", "south_korea", "South Korea", "Южная Корея", "korea корея"),
    country("ss", "ss", "South Sudan", "Южный Судан", ""),
    country("es", "spain", "Spain", "Испания", ""),
    country("lk", "lk", "Sri Lanka", "Шри-Ланка", "ceylon цейлон"),
    country("sd", "sd", "Sudan", "Судан", ""),
    country("sr", "sr", "Suriname", "Суринам", ""),
    country("sj", "sj", "Svalbard and Jan Mayen", "Шпицберген и Ян-Майен", ""),
    country("se", "swedish", "Sweden", "Швеция", ""),
    country("ch", "ch", "Switzerland", "Швейцария", ""),
    country("sy", "sy", "Syria", "Сирия", ""),
    country("st", "st", "São Tomé and Príncipe", "Сан-Томе и Принсипи", ""),
    country("tw", "taiwan", "Taiwan", "Тайвань", ""),
    country("tj", "tj", "Tajikistan", "Таджикистан", ""),
    country("tz", "tz", "Tanzania", "Танзания", ""),
    country("th", "th", "Thailand", "Таиланд", "siam phuket пхукет"),
    country("tl", "tl", "Timor-Leste", "Восточный Тимор", "east timor"),
    country("tg", "tg", "Togo", "Того", ""),
    country("tk", "tk", "Tokelau", "Токелау", ""),
    country("to", "to", "Tonga", "Тонга", ""),
    country("tt", "tt", "Trinidad and Tobago", "Тринидад и Тобаго", ""),
    country("tn", "tn", "Tunisia", "Тунис", ""),
    country("tr", "turkish", "Turkey", "Турция", "türkiye"),
    country("tm", "tm", "Turkmenistan", "Туркменистан", ""),
    country("tc", "tc", "Turks and Caicos Islands", "Теркс и Кайкос", ""),
    country("tv", "tv", "Tuvalu", "Тувалу", ""),
    country("ug", "ug", "Uganda", "Уганда", ""),
    country("ua", "ukrainian", "Ukraine", "Украина", ""),
    country("ae", "ae", "United Arab Emirates", "ОАЭ", "uae emirates dubai объединенные арабские эмираты дубай"),
    country("gb", "uk", "United Kingdom", "Великобритания", "uk great britain england scotland wales англия британия шотландия соединенное королевство"),
    country("us", "usa", "United States", "США", "usa america сша америка соединенные штаты"),
    country("uy", "uy", "Uruguay", "Уругвай", ""),
    country("um", "um", "US Outlying Islands", "Внешние острова США", ""),
    country("vi", "vi", "US Virgin Islands", "Американские Виргинские острова", ""),
    country("uz", "uz", "Uzbekistan", "Узбекистан", ""),
    country("vu", "vu", "Vanuatu", "Вануату", ""),
    country("va", "va", "Vatican City", "Ватикан", "holy see"),
    country("ve", "ve", "Venezuela", "Венесуэла", ""),
    country("vn", "vietnamese", "Vietnam", "Вьетнам", ""),
    country("wf", "wf", "Wallis and Futuna", "Уоллис и Футуна", ""),
    country("eh", "eh", "Western Sahara", "Западная Сахара", ""),
    country("ye", "ye", "Yemen", "Йемен", ""),
    country("zm", "zm", "Zambia", "Замбия", ""),
    country("zw", "zw", "Zimbabwe", "Зимбабве", ""),
];

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn codes(text: &str, russian: bool) -> Vec<&'static str> {
        search(text, russian).into_iter().map(|country| country.code).collect()
    }

    #[test]
    fn every_country_is_there_once() {
        let mut codes: Vec<_> = COUNTRIES.iter().map(|country| country.code).collect();
        let mut ids: Vec<_> = COUNTRIES.iter().map(|country| country.id).collect();
        for list in [&mut codes, &mut ids] {
            list.sort_unstable();
            list.dedup();
            assert_eq!(list.len(), COUNTRIES.len());
        }
        for country in COUNTRIES {
            assert!(country.code.len() == 2 && !country.english.is_empty(), "{country:?}");
            assert!(country.russian.starts_with(|letter| letter >= 'А'), "{country:?}");
            assert_eq!(country.also, country.also.to_lowercase());
            assert!(country.id.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'_'));
        }
    }

    #[test]
    fn countries_are_found_by_any_of_their_names() {
        for (text, russian, first) in [
            ("таи", true, "th"),
            ("Thai", true, "th"),
            ("РОС", true, "ru"),
            ("америка", true, "us"),
            ("сша", true, "us"),
            ("usa", false, "us"),
            ("us", false, "us"),
            ("англия", true, "gb"),
            ("пхукет", true, "th"),
            ("cote", false, "ci"),
            ("гвинея", true, "gn"),
            (" germany ", false, "de"),
        ] {
            assert_eq!(codes(text, russian).first(), Some(&first), "{text}");
        }
        assert_eq!(codes("корея", true), ["kp", "kr"]);
        assert!(codes("", true).is_empty() && codes("нет такой", true).is_empty());
        assert_eq!(codes("остров", true), codes("ОСТРОВ", true));
    }

    #[test]
    fn addresses_name_the_language_and_the_country() {
        assert_eq!(
            find("ru").unwrap().address(true),
            "https://calendar.google.com/calendar/ical/ru.russian\
             %23holiday%40group.v.calendar.google.com/public/basic.ics"
        );
        assert!(find("th").unwrap().address(false).contains("/en.th%23"));
        // In this list "sa" is the south of Africa.
        assert!(find("za").unwrap().address(false).contains("/en.sa%23"));
        assert!(find("xx").is_none());
    }
}
