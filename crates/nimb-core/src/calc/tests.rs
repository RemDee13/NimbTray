#![allow(clippy::unwrap_used)]

use std::sync::LazyLock;

use super::*;

static BOOK: LazyLock<Book> = LazyLock::new(Book::new);
static RATES: LazyLock<Rates> = LazyLock::new(|| {
    Rates::read(
        r#"{"result":"success","time_last_update_unix":1798329751,
        "time_next_update_unix":1798417821,"base_code":"USD","rates":{"USD":1,"EUR":0.934427,
        "RUB":82.174129,"THB":33.931489,"CNY":6.690327,"GBP":0.8,"KZT":500,"CZK":20,"JPY":150}}"#,
    )
    .unwrap()
});

fn answer(text: &str, russian: bool, rates: Option<&Rates>) -> String {
    let choices = Choices::default();
    let calculator = Calculator { book: &BOOK, rates, favourites: &choices.currencies, russian };
    match calculator.calculate(text) {
        Outcome::Nothing => "nothing".to_owned(),
        Outcome::Impossible => "impossible".to_owned(),
        Outcome::NoRates => "no rates".to_owned(),
        Outcome::Answer(answer) => {
            choices.style(russian).amount(answer.amount, &BOOK).replace('\u{a0}', " ")
        }
    }
}

fn check(russian: bool, cases: &[(&str, &str)]) {
    let wrong: Vec<_> = cases
        .iter()
        .map(|(text, right)| (*text, *right, answer(text, russian, Some(&RATES))))
        .filter(|(_, right, found)| right != found)
        .collect();
    assert!(wrong.is_empty(), "(typed, expected, found): {wrong:#?}");
}

#[test]
fn the_examples_of_the_plan() {
    check(
        true,
        &[
            ("100 тысяч бат в долларах", "2 947,11 $"),
            ("15% от 4200 + 380", "1 010"),
            ("6 футов 2 дюйма в см", "187,96 см"),
            ("1,5 млн руб в евро", "17 056,96 €"),
            ("100 thb usd", "2,95 $"),
            ("3,5 сотки в м²", "350 м²"),
            ("48 × 12", "576"),
            ("5 миль", "8,05 км"),
            ("1 200 € в батах", "43 575,14 ฿"),
            ("1 бат в долларах", "0,0295 $"),
            ("5 / 0", "impossible"),
        ],
    );
}

#[test]
fn plain_calculations() {
    check(
        true,
        &[
            ("2+2", "4"),
            ("2+2=", "4"),
            ("=2+2", "4"),
            ("2 + 2 * 2", "6"),
            ("(2 + 2) * 2", "8"),
            ("2 (3 + 4)", "14"),
            ("(2 + 3) (4 + 1)", "25"),
            ("0,1 + 0,2", "0,3"),
            ("0.1 + 0.2", "0,3"),
            (",5 * 2", "1"),
            ("10 / 4", "2,5"),
            ("10 : 4", "2,5"),
            ("10 ÷ 3", "3,33"),
            ("1/3*3", "1"),
            ("1/8", "0,125"),
            ("7 - 10", "−3"),
            ("7 − 10", "−3"),
            ("-3 * -2", "6"),
            ("2^10", "1 024"),
            ("2**3", "8"),
            ("2^3^2", "512"),
            ("-2^2", "−4"),
            ("2^-1", "0,5"),
            ("5²", "25"),
            ("5 в квадрате", "25"),
            ("2 в кубе", "8"),
            ("2 в степени 8", "256"),
            ("√144", "12"),
            ("корень из 2", "1,41"),
            ("sqrt(16) + 1", "5"),
            ("√-1", "impossible"),
            ("0^-1", "impossible"),
            ("1 / (3 - 3)", "impossible"),
            ("5 x 3", "15"),
            ("5х3", "15"),
            ("3 на 4", "12"),
            ("12 умножить на 3", "36"),
            ("12 разделить на 5", "2,4"),
            ("пять плюс два", "7"),
            ("десять минус три", "7"),
            ("1 234 567 + 1", "1 234 568"),
            ("1234567,5", "1 234 567,5"),
            ("1.234.567", "1 234 567"),
            ("1,234,567.5", "1 234 567,5"),
            ("1.234,5", "1 234,5"),
            ("1,234", "1,234"),
            ("2e3", "2 000"),
            ("2e-3", "0,002"),
            ("пи * 2", "6,28"),
            ("0,1 / 3", "0,0333"),
            ("99999999999999999999 * 99999999999999999999", "1e40"),
            ("10^14", "100 000 000 000 000"),
            ("10^15", "1e15"),
            ("1234567890123456", "1 234 567 890 123 456"),
            ("2^64", "18 446 744 073 709 551 616"),
            ("-(2^60)", "−1 152 921 504 606 846 976"),
            ("2^80", "1,21e24"),
            ("сколько будет 2 + 2?", "4"),
        ],
    );
}

#[test]
fn percentages() {
    check(
        true,
        &[
            ("15%", "0,15"),
            ("15% от 200", "30"),
            ("15 % от 200", "30"),
            ("200 + 15%", "230"),
            ("200 - 15%", "170"),
            ("200 * 15%", "30"),
            ("200 / 50%", "400"),
            ("5% + 3%", "8 %"),
            ("30 от 200", "15 %"),
            ("30 от 200 в %", "15 %"),
            ("0,25 в %", "25 %"),
            ("15 процентов от 200", "30"),
            ("половина от 300", "150"),
            ("20% от 1000 бат в рублях", "484,35 ₽"),
            ("1000 бат + 7%", "1 070,00 ฿"),
            ("7,5% от 80 кг", "6 кг"),
        ],
    );
    check(false, &[("15% of 200", "30"), ("half of 300", "150"), ("30 of 200", "15%")]);
}

#[test]
fn numbers_in_words() {
    check(
        true,
        &[
            ("тысяча", "1 000"),
            ("5 тыс", "5 000"),
            ("5 тыс.", "5 000"),
            ("5к", "5 000"),
            ("100k", "100 000"),
            ("1,5 млн", "1 500 000"),
            ("2 миллиона", "2 000 000"),
            ("3 млрд", "3 000 000 000"),
            ("1 млн 200 тыс", "1 200 000"),
            ("сто двадцать пять", "125"),
            ("сто двадцать пять тысяч триста", "125 300"),
            ("двести тысяч", "200 000"),
            ("полтора миллиона", "1 500 000"),
            ("два с половиной миллиона", "2 500 000"),
            ("полмиллиона", "nothing"),
            ("пол литра в мл", "500 мл"),
            ("поллитра в мл", "500 мл"),
            ("полчаса в минутах", "30 мин"),
            ("полкило в граммах", "500 г"),
            ("5 т.р. в долларах", "60,85 $"),
            ("5 т р в долларах", "60,85 $"),
            ("тысяча бат в долларах", "29,47 $"),
            ("миллион рублей в долларах", "12 169,28 $"),
        ],
    );
    check(
        false,
        &[
            ("one hundred twenty five", "125"),
            ("two million", "2,000,000"),
            ("a million", "1,000,000"),
            ("two and a half thousand", "2,500"),
            ("$2m in eur", "€1,868,854.00"),
            ("$1.5k in eur", "€1,401.64"),
            ("1,000", "1,000"),
            ("1,000.5 + 1", "1,001.5"),
            ("1,5 + 1", "2.5"),
            ("a dozen", "12"),
        ],
    );
}

#[test]
fn currencies_are_found_by_code_sign_and_word() {
    check(
        true,
        &[
            ("100 долларов в рублях", "8 217,41 ₽"),
            ("100 долл. в руб.", "8 217,41 ₽"),
            ("100$ в ₽", "8 217,41 ₽"),
            ("$100 в ₽", "8 217,41 ₽"),
            ("$ 100 ₽", "8 217,41 ₽"),
            ("usd 100 rub", "8 217,41 ₽"),
            ("100 USD -> RUB", "8 217,41 ₽"),
            ("100 usd → rub", "8 217,41 ₽"),
            ("100 usd = rub", "8 217,41 ₽"),
            ("100 usd to rub", "8 217,41 ₽"),
            ("100 баксов в рубли", "8 217,41 ₽"),
            ("переведи 100 долларов на рубли", "8 217,41 ₽"),
            ("сколько будет 100 долларов в рублях?", "8 217,41 ₽"),
            ("100 долларов это сколько в рублях", "8 217,41 ₽"),
            ("сколько рублей в 100 долларах", "8 217,41 ₽"),
            ("сколько бат в долларе", "33,93 ฿"),
            ("курс доллара к рублю", "82,17 ₽"),
            ("доллар к рублю", "82,17 ₽"),
            ("usd thb", "33,93 ฿"),
            ("usd-thb", "33,93 ฿"),
            ("курс доллара", "0,93 €"),
            ("100 бат", "2,95 $"),
            ("100 долларов", "93,44 €"),
            ("100 долл сша в бат", "3 393,15 ฿"),
            ("100 долларов + 50 евро", "153,51 $"),
            ("(100 + 50) usd в eur", "140,16 €"),
            ("100 usd / 4", "25,00 $"),
            ("100 usd / 50 eur", "1,868854"),
            ("100 usd в eur в rub", "8 217,41 ₽"),
            ("100 фунтов в долларах", "125,00 $"),
            ("100 тенге в рублях", "16,43 ₽"),
            ("100 чешских крон в евро", "4,67 €"),
            ("100 крон в евро", "4,67 €"),
            ("1000 йен в долларах", "6,67 $"),
            ("100 юаней в долларах", "14,95 $"),
            ("100 ¥ в долларах", "14,95 $"),
            ("100 долларов в юанях", "669,03 ¥"),
            ("1 доллар в иенах", "150,00 JP¥"),
            ("100 швейцарских франков в долларах", "no rates"),
            ("100 долларов в км", "nothing"),
            ("0 долларов в рублях", "0,00 ₽"),
            ("-100 usd в eur", "−93,44 €"),
        ],
    );
    check(
        false,
        &[
            ("100 thb in usd", "$2.95"),
            ("100 thb usd", "$2.95"),
            ("convert 100 dollars to rubles", "₽8,217.41"),
            ("100 dollars as euros", "€93.44"),
            ("how many baht in 5 dollars", "฿169.66"),
            ("what is 100 euro in pounds", "£85.61"),
            ("-100 usd in eur", "−€93.44"),
            ("1 usd in kzt", "₸500.00"),
        ],
    );
}

#[test]
fn a_question_about_a_price_asks_for_the_last_unit() {
    check(
        true,
        &[
            ("сколько стоит доллар в рублях", "82,17 ₽"),
            ("Сколько стоит доллар в рублях?", "82,17 ₽"),
            ("сколько стоит 1 доллар в рублях", "82,17 ₽"),
            ("сколько стоят 100 долларов в рублях", "8 217,41 ₽"),
            ("сколько стоит доллар", "0,93 €"),
            ("сколько стоит доллар + 5% в рублях", "86,28 ₽"),
            ("сколько будет евро в батах", "36,31 ฿"),
            ("сколько будет $100 в рублях", "8 217,41 ₽"),
            ("сколько будет миля в км", "1,61 км"),
            // The first unit is still asked for where the amount belongs to the second.
            ("сколько бат в долларе", "33,93 ฿"),
            ("сколько бат стоит доллар", "33,93 ฿"),
            ("сколько рублей в 100 долларах", "8 217,41 ₽"),
            ("сколько рублей стоят 100 долларов", "8 217,41 ₽"),
            ("сколько будет рублей в 100 долларах", "8 217,41 ₽"),
            ("сколько будет рублей 100 долларов", "8 217,41 ₽"),
            ("сколько будет 2 + 2?", "4"),
            ("сколько стоит", "nothing"),
        ],
    );
    check(
        false,
        &[
            ("how much is a dollar in rubles", "₽82.17"),
            ("how much is $100 in rubles?", "₽8,217.41"),
            ("how much are 100 dollars in rubles", "₽8,217.41"),
            ("how much is $100", "€93.44"),
            ("how many baht in a dollar", "฿33.93"),
            ("how many baht is a dollar", "฿33.93"),
        ],
    );
    assert_eq!(answer("сколько стоит доллар в рублях", true, None), "no rates");
}

#[test]
fn a_fraction_of_something_is_a_part_of_it() {
    check(
        true,
        &[
            ("1/2 от 300", "150"),
            ("3/4 от 200", "150"),
            ("1/2 от 100 долларов", "50,00 $"),
            ("100 + 1/2 от 300", "250"),
            ("30 от 200", "15 %"),
            ("0,5 от 200", "0,25 %"),
            ("30/2 от 200", "7,5 %"),
            ("1/2 * 30 от 200", "7,5 %"),
            ("15 % от 200", "30"),
            ("1/2", "0,5"),
        ],
    );
    check(false, &[("1/3 of 90", "30"), ("3/4 of 200", "150"), ("30 of 200", "15%")]);
}

#[test]
fn temperatures_of_two_units_are_subtracted() {
    check(
        true,
        &[
            ("25 °C - 50 °F", "15 °C"),
            ("300 K - 20 °C", "6,85 К"),
            ("300 К - 20 °C", "6,85 К"),
            ("300 кельвинов - 20 °C", "6,85 К"),
            ("25 °C - 5 °C", "20 °C"),
            ("25 °C - 5", "20 °C"),
            ("5 км - 300 м", "4,7 км"),
            ("200 - 15%", "170"),
            ("300к - 20", "299 980"),
        ],
    );
    check(false, &[("300 K - 20 °C", "6.85 K"), ("77 °F - 5 °C", "36 °F")]);
}

#[test]
fn without_rates_only_money_waits() {
    for (text, right) in [
        ("100 бат в долларах", "no rates"),
        ("100 бат", "no rates"),
        ("100 фунтов", "45,36 кг"),
        ("5 миль", "8,05 км"),
        ("100 бат + 50 бат", "150,00 ฿"),
        ("100 бат в бат", "100,00 ฿"),
    ] {
        assert_eq!(answer(text, true, None), right, "{text}");
    }
}

#[test]
fn units_of_every_kind() {
    check(
        true,
        &[
            ("6'2\" в см", "187,96 см"),
            ("6'2 в см", "187,96 см"),
            ("6 фт 2 дюйма", "nothing"),
            ("10 дюймов в см", "25,4 см"),
            ("10 in cm", "25,4 см"),
            ("10 in in cm", "25,4 см"),
            ("10 cm in in", "3,94 дюйм"),
            ("1 км + 500 м", "1,5 км"),
            ("5 км - 300 м в м", "4 700 м"),
            ("5 м-3 м", "2 м"),
            ("3 м * 4 м", "12 м²"),
            ("3 м на 4 м", "12 м²"),
            ("3 м * 4 м * 2,5 м в литрах", "30 000 л"),
            ("6 соток в га", "0,06 га"),
            ("1 га в сотках", "100 сотка"),
            ("1 рай в м2", "1 600 м²"),
            ("50 кв. м в кв. футах", "538,2 фут²"),
            ("50 кв.м в м^2", "50 м²"),
            ("5 галлонов в литрах", "18,93 л"),
            ("250 мл в чашках", "1,06 чашка"),
            ("2 куба в литрах", "2 000 л"),
            ("180 фунтов в кг", "81,65 кг"),
            ("3 унции в граммах", "85,05 г"),
            ("1 тройская унция в г", "31,1 г"),
            ("70 кг в фунтах", "154,32 фунт"),
            ("36,6 °C в °F", "97,88 °F"),
            ("-40 c в f", "−40 °F"),
            ("98.6 F в градусах Цельсия", "37 °C"),
            ("25 градусов", "77 °F"),
            ("300 к в с", "26,85 °C"),
            ("0 c в к", "273,15 К"),
            ("100 км/ч в миль/ч", "62,14 миля/ч"),
            ("100 км в час в м/с", "27,78 м/с"),
            ("60 mph", "96,56 км/ч"),
            ("150 км / 2 ч", "75 км/ч"),
            ("90 км/ч * 40 мин", "60 км"),
            ("100 км / 50 км/ч", "2 ч"),
            ("100 км / (50 км/ч)", "2 ч"),
            ("1 ч 30 мин в минутах", "90 мин"),
            ("1 час и 30 минут в секундах", "5 400 с"),
            ("90 с", "1,5 мин"),
            ("2 года в днях", "730,49 дн."),
            ("10 ГБ в МБ", "10 000 МБ"),
            ("1 ГиБ в МБ", "1 073,74 МБ"),
            ("100 мбит в мбайт", "nothing"),
            ("100 мегабит в мегабайтах", "12,5 МБ"),
            ("2 атм в бар", "2,03 бар"),
            ("760 мм рт. ст. в гПа", "1 013,25 гПа"),
            ("2 кгс/см² в бар", "1,96 бар"),
            ("30 psi в бар", "2,07 бар"),
            ("500 ккал в кДж", "2 092 кДж"),
            ("2 кВт * 3 ч", "6 кВт·ч"),
            ("100 квт⋅ч в МДж", "360 МДж"),
            ("150 л.с. в кВт", "110,32 кВт"),
            ("150 лошадиных сил в квт", "110,32 кВт"),
            ("180 градусов в радианах", "3,14 рад"),
            ("8 л на 100 км в mpg", "29,4 миля/галлон"),
            ("30 миль на галлон в л/100 км", "7,84 л/100 км"),
            ("0 mpg в л/100", "nothing"),
            ("0 mpg в л/100км", "impossible"),
            ("12,5 км/л в л/100км", "8 л/100 км"),
            ("5 км / 2 км", "2,5"),
            ("5 + 3 км", "8 км"),
            ("5 кг + 3 км", "nothing"),
            ("5 кг * 3 кг", "nothing"),
            ("5 в км", "nothing"),
        ],
    );
    check(
        false,
        &[
            ("5 ft 7 in in cm", "170.18 cm"),
            ("5 feet and 7 inches to cm", "170.18 cm"),
            ("half a mile in km", "0.805 km"),
            ("a mile in km", "1.61 km"),
            ("100 a in ha", "1 ha"),
            ("100 sq ft in m2", "9.29 m²"),
            ("350 f in c", "176.67 °C"),
            ("1 cup in ml", "236.59 ml"),
            ("200 hp", "149.14 kW"),
            ("150 kW", "201.15 hp"),
            ("how many seconds in 2 hours", "7,200 s"),
        ],
    );
}

#[test]
fn what_is_not_finished_shows_what_is_there() {
    check(
        true,
        &[
            ("", "nothing"),
            (" ", "nothing"),
            ("1", "1"),
            ("1 +", "1"),
            ("1 + (", "1"),
            ("(1 + 2", "3"),
            ("(1 + 2) *", "3"),
            ("100 тысяч ба", "100 000"),
            ("100 тысяч бат в", "2 947,11 $"),
            ("100 тысяч бат в дол", "2 947,11 $"),
            ("100 тысяч бат в долларо", "2 947,11 $"),
            ("6 футов 2", "1,83 м"),
            ("6 футов 2 дюй", "1,83 м"),
            ("15% от", "0,15"),
            ("привет", "nothing"),
            ("привет 5", "nothing"),
            ("5 абракадабр", "nothing"),
            ("5 5", "nothing"),
            ("5 и 5", "nothing"),
            ("5 а 5", "nothing"),
            ("*", "nothing"),
            ("* 5", "nothing"),
            (")", "nothing"),
            ("5)", "nothing"),
            ("()", "nothing"),
            ("1.2.3", "nothing"),
            ("$", "0,93 €"),
        ],
    );
}

#[test]
fn nothing_that_can_be_typed_panics() {
    let pieces = [
        "1",
        "0",
        "9999999999999999999999999999999999999999",
        "0,1",
        "1e308",
        "1e-308",
        "%",
        "(",
        ")",
        "+",
        "-",
        "*",
        "/",
        "^",
        "√",
        "$",
        "бат",
        "в",
        "in",
        "км",
        "'",
        "\"",
        "°",
        "c",
        "mpg",
        "от",
        "тысяч",
        "триллион",
        "с половиной",
        "сколько",
        "к",
        "м2",
        "²",
        ".",
        ",",
        "е",
        "\u{0}",
        "🙂",
        "İ",
        "ß",
        "½",
    ];
    // Always the same row of pieces, but one that nobody would think of.
    let mut state = 1_u64;
    for _ in 0..10_000 {
        let mut text = String::new();
        for _ in 0..8 {
            state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040);
            let place = usize::try_from(state >> 33).unwrap();
            text.push_str(pieces[place % pieces.len()]);
            if place.is_multiple_of(3) {
                text.push(' ');
            }
        }
        for russian in [true, false] {
            let _ = answer(&text, russian, Some(&RATES));
        }
    }
    for text in ["(".repeat(400), "-".repeat(399) + "1", "2^".repeat(199) + "2", "9".repeat(400)] {
        let _ = answer(&text, true, None);
    }
    assert_eq!(answer(&"1".repeat(401), true, None), "nothing");
}

#[test]
fn numbers_stay_exact() {
    let number = |text| Number::read(text).unwrap();
    let sum = (0..10).try_fold(Number::ZERO, |sum, _| sum.plus(number("0.1"))).unwrap();
    assert!(sum.is("1"));
    assert!(number("0.1").plus(number("0.2")).unwrap().is("0.3"));
    assert!(number("1").divide(number("3")).unwrap().multiply(number("3")).unwrap().is("1"));
    assert!(number("1.5e3").is("1500"));
    assert!(number("1e-3").is("0.001"));
    assert!(number("2").divide(Number::ZERO).is_none());
    assert_eq!(number("2.345").digits(2), ("2".to_owned(), "35".to_owned()));
    assert_eq!(number("0.999").digits(2), ("1".to_owned(), "00".to_owned()));
    for text in ["", ".", "1.2.3", "abc", "-1", "1e", "1e999999999999"] {
        assert!(Number::read(text).is_none(), "{text}");
    }
}

#[test]
fn a_copied_number_has_nothing_between_its_digits() {
    let choices = Choices::default();
    let copied = |text: &str, russian| {
        let calculator = Calculator {
            book: &BOOK,
            rates: Some(&RATES),
            favourites: &choices.currencies,
            russian,
        };
        let Outcome::Answer(answer) = calculator.calculate(text) else { panic!("{text}") };
        choices.style(russian).copied(answer.amount, &BOOK)
    };
    assert_eq!(copied("100 тысяч бат в долларах", true), "2947,11");
    assert_eq!(copied("100 тысяч бат в долларах", false), "2947.11");
    assert_eq!(copied("7 - 2000", true), "-1993");
}

#[test]
fn an_answer_says_where_it_came_from() {
    let choices = Choices::default();
    let calculator = Calculator {
        book: &BOOK,
        rates: Some(&RATES),
        favourites: &choices.currencies,
        russian: true,
    };
    let read = |text| match calculator.calculate(text) {
        Outcome::Answer(answer) => answer,
        other => panic!("{text}: {other:?}"),
    };
    let code = |amount: Amount| BOOK.unit(amount.unit.unwrap()).code;

    let money = read("100 тысяч бат в долларах");
    assert_eq!(code(money.source.unwrap()), "THB");
    assert!(money.source.unwrap().number.is("100000"));
    assert_eq!(code(money.amount), "USD");
    assert!(money.money && !money.trivial);

    let way = read("5 миль");
    assert_eq!((code(way.source.unwrap()), code(way.amount)), ("mi", "km"));
    assert!(!way.money);

    assert!(read("125").trivial);
    assert!(!read("125 + 1").trivial);
    assert!(read("125 + 1").source.is_none());

    assert!(calculator.number("1 200,5").unwrap().is("1200.5"));
    assert!(calculator.number("2 + 2").unwrap().is("4"));
    assert!(calculator.number("5 км").is_none());
    assert!(calculator.number("").is_none());
}

#[test]
fn the_tables_are_complete() {
    assert_eq!(BOOK.of_kind(Kind::Currency).count(), 166);
    for kind in Kind::ALL {
        let units: Vec<_> = BOOK.of_kind(kind).collect();
        assert!(units.len() > 2, "{kind:?}");
        for code in kind.first_pair() {
            assert!(BOOK.find(kind, code).is_some(), "{kind:?} {code}");
        }
        for id in units {
            let unit = BOOK.unit(id);
            assert_eq!(BOOK.find(kind, unit.code), Some(id), "{} is there twice", unit.code);
            for russian in [true, false] {
                assert!(!unit.name(russian).is_empty() && !unit.sign(russian).is_empty());
                if kind != Kind::Currency {
                    let partner = BOOK.partner(id, russian);
                    assert!(partner.is_some_and(|other| other != id), "{}", unit.code);
                }
                // The sign and the name can be typed.
                for text in [unit.sign(russian), unit.name(russian)] {
                    let atoms = atoms::cut(text, false, &BOOK).unwrap();
                    let (length, units) = BOOK.read(&atoms);
                    let known = length == atoms.len() && units.contains(&id);
                    assert!(known || text == unit.name(russian), "{text}");
                }
            }
            if kind != Kind::Currency {
                let there = unit.to_base(Number::whole(7)).unwrap();
                let back = unit.of_base(there).unwrap().to_f64();
                assert!((back - 7.0).abs() < 1e-9, "{}", unit.code);
            }
        }
    }
    assert_eq!(
        UNITS_IN_FILE,
        Kind::ALL[1..].iter().map(|kind| BOOK.of_kind(*kind).count()).sum::<usize>()
    );
}

/// A line that could not be read would be missing without a word.
const UNITS_IN_FILE: usize = 125;

#[test]
fn a_currency_has_a_name_without_its_country() {
    let short = |code, russian| {
        BOOK.unit(BOOK.find(Kind::Currency, code).unwrap()).short(russian).to_owned()
    };
    for (code, name) in [
        ("USD", "доллар"),
        ("EUR", "евро"),
        ("RUB", "рубль"),
        ("CNY", "юань"),
        ("THB", "бат"),
        ("TWD", "доллар"),
        ("PLN", "злотый"),
        ("CZK", "крона"),
        ("KRW", "вона"),
    ] {
        assert_eq!(short(code, true), name);
    }
    assert_eq!(short("THB", false), "baht");
    assert_eq!(short("EUR", false), "euro");
}

#[test]
fn a_search_finds_units_by_any_name() {
    let found = |kind, query| -> Vec<&str> {
        BOOK.search(kind, query).into_iter().map(|id| BOOK.unit(id).code).collect()
    };
    assert_eq!(found(Kind::Currency, "бат"), ["THB"]);
    assert_eq!(found(Kind::Currency, "THB"), ["THB"]);
    assert_eq!(found(Kind::Currency, "Тай"), ["THB", "TWD"]);
    assert!(found(Kind::Currency, "доллар").len() > 20);
    assert_eq!(found(Kind::Currency, "доллар канад"), ["CAD"]);
    assert!(found(Kind::Currency, "€").contains(&"EUR"));
    assert_eq!(found(Kind::Currency, "").len(), 166);
    assert_eq!(found(Kind::Area, "сот"), ["a"]);
    assert!(found(Kind::Currency, "нет такой").is_empty());
}
