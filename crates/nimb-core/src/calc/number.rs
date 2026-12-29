//! Fractions instead of floating point, so that 0.1 + 0.2 is 0.3 and a third of three is one.

/// Exact as long as the numerator and the denominator fit. What is larger is rounded like in any
/// other calculator.
#[derive(Debug, Clone, Copy)]
pub enum Number {
    /// In lowest terms, and the denominator is positive.
    Exact(i128, i128),
    Near(f64),
}

/// The longest fraction that is shown in full.
const LONGEST_FRACTION: u32 = 10;

impl Number {
    pub const ZERO: Self = Self::Exact(0, 1);
    pub const ONE: Self = Self::Exact(1, 1);

    pub const fn whole(value: i128) -> Self {
        Self::Exact(value, 1)
    }

    pub fn ratio(numerator: i128, denominator: i128) -> Option<Self> {
        if denominator == 0 {
            return None;
        }
        let divisor = gcd(numerator, denominator)?;
        let (numerator, denominator) = (numerator / divisor, denominator / divisor);
        if denominator < 0 {
            Some(Self::Exact(numerator.checked_neg()?, denominator.checked_neg()?))
        } else {
            Some(Self::Exact(numerator, denominator))
        }
    }

    /// Reads digits with one point, and an exponent such as `1.6e-19`. No sign and no spaces.
    pub fn read(text: &str) -> Option<Self> {
        let (digits, exponent) = match text.split_once(['e', 'E']) {
            Some((digits, exponent)) => (digits, exponent.parse::<i32>().ok()?),
            None => (text, 0),
        };
        let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
        let all = whole.bytes().chain(fraction.bytes());
        if whole.len() + fraction.len() == 0 || !all.clone().all(|digit| digit.is_ascii_digit()) {
            return None;
        }
        let exact = || {
            let value = all.clone().try_fold(0_i128, |value, digit| {
                value.checked_mul(10)?.checked_add(i128::from(digit - b'0'))
            })?;
            let places = i32::try_from(fraction.len()).ok()?.checked_sub(exponent)?;
            let scale = 10_i128.checked_pow(places.unsigned_abs())?;
            if places >= 0 {
                Self::ratio(value, scale)
            } else {
                Some(Self::whole(value.checked_mul(scale)?))
            }
        };
        exact().or_else(|| Self::near(text.parse().ok()?))
    }

    /// Reads what [`Self::read`] reads, or two of them with a slash.
    pub(super) fn read_ratio(text: &str) -> Option<Self> {
        match text.split_once('/') {
            Some((one, other)) => Self::read(one)?.divide(Self::read(other)?),
            None => Self::read(text),
        }
    }

    fn near(value: f64) -> Option<Self> {
        value.is_finite().then_some(Self::Near(value))
    }

    pub fn to_f64(self) -> f64 {
        match self {
            Self::Exact(numerator, denominator) => numerator as f64 / denominator as f64,
            Self::Near(value) => value,
        }
    }

    pub fn is_zero(self) -> bool {
        match self {
            Self::Exact(numerator, _) => numerator == 0,
            Self::Near(value) => value == 0.0,
        }
    }

    pub fn is_negative(self) -> bool {
        match self {
            Self::Exact(numerator, _) => numerator < 0,
            Self::Near(value) => value < 0.0,
        }
    }

    pub fn is_whole(self) -> bool {
        matches!(self, Self::Exact(_, 1))
    }

    /// A whole number with more than so many digits before its last zeros.
    pub(super) fn has_more_digits(self, most: u32) -> bool {
        let Self::Exact(mut rest, 1) = self else { return false };
        while rest != 0 && rest % 10 == 0 {
            rest /= 10;
        }
        10_u128.checked_pow(most).is_some_and(|limit| rest.unsigned_abs() >= limit)
    }

    pub fn negate(self) -> Self {
        match self {
            Self::Exact(numerator, denominator) => {
                numerator.checked_neg().map_or(Self::Near(-self.to_f64()), |numerator| {
                    Self::Exact(numerator, denominator)
                })
            }
            Self::Near(value) => Self::Near(-value),
        }
    }

    pub fn plus(self, other: Self) -> Option<Self> {
        let exact = || {
            let (Self::Exact(a, b), Self::Exact(c, d)) = (self, other) else { return None };
            let shared = gcd(b, d)?;
            let (left, right) = (a.checked_mul(d / shared)?, c.checked_mul(b / shared)?);
            Self::ratio(left.checked_add(right)?, (b / shared).checked_mul(d)?)
        };
        exact().or_else(|| Self::near(self.to_f64() + other.to_f64()))
    }

    pub fn subtract(self, other: Self) -> Option<Self> {
        self.plus(other.negate())
    }

    pub fn multiply(self, other: Self) -> Option<Self> {
        let exact = || {
            let (Self::Exact(a, b), Self::Exact(c, d)) = (self, other) else { return None };
            // Before the multiplication, so that large ones fit more often.
            let (one, two) = (gcd(a, d)?, gcd(c, b)?);
            Self::ratio((a / one).checked_mul(c / two)?, (b / two).checked_mul(d / one)?)
        };
        exact().or_else(|| Self::near(self.to_f64() * other.to_f64()))
    }

    /// `None` also for a division by zero.
    pub fn divide(self, other: Self) -> Option<Self> {
        if other.is_zero() {
            return None;
        }
        match other {
            Self::Exact(numerator, denominator) if numerator != i128::MIN => {
                self.multiply(Self::ratio(denominator, numerator)?)
            }
            _ => Self::near(self.to_f64() / other.to_f64()),
        }
    }

    pub fn power(self, exponent: Self) -> Option<Self> {
        let exact = || {
            let Self::Exact(times, 1) = exponent else { return None };
            // Whatever is not 0 or 1 leaves the range before that.
            let times = i32::try_from(times).ok().filter(|times| times.abs() <= 1024)?;
            let (mut result, mut base) = (Self::ONE, self);
            let mut left = times.unsigned_abs();
            while left > 0 {
                if left & 1 == 1 {
                    result = result.multiply(base)?;
                }
                left >>= 1;
                if left > 0 {
                    base = base.multiply(base)?;
                }
            }
            if times < 0 { Self::ONE.divide(result) } else { Some(result) }
        };
        exact().or_else(|| Self::near(self.to_f64().powf(exponent.to_f64())))
    }

    pub fn root(self) -> Option<Self> {
        if let Self::Exact(a, b) = self
            && let (Some(one), Some(two)) = (a.checked_isqrt(), b.checked_isqrt())
            && one * one == a
            && two * two == b
        {
            return Self::ratio(one, two);
        }
        Self::near(self.to_f64().sqrt())
    }

    /// How many places after the point it has, if they end soon.
    pub(super) fn places(self) -> Option<u32> {
        let Self::Exact(_, denominator) = self else { return None };
        (0..=LONGEST_FRACTION).find(|places| 10_i128.pow(*places) % denominator == 0)
    }

    /// The digits without a sign, before and after the point. Halves are rounded up.
    pub(super) fn digits(self, places: u32) -> (String, String) {
        let exact = || {
            let Self::Exact(numerator, denominator) = self else { return None };
            let scale = 10_u128.checked_pow(places)?;
            let (value, denominator) = (numerator.unsigned_abs(), denominator.unsigned_abs());
            let (whole, rest) = (value / denominator, value % denominator);
            let doubled = rest.checked_mul(scale)?.checked_mul(2)?.checked_add(denominator)?;
            let fraction = doubled / denominator.checked_mul(2)?;
            let whole = whole + fraction / scale;
            Some(format!("{whole}.{:0width$}", fraction % scale, width = places as usize))
        };
        let near = || format!("{:.*}", places as usize, self.to_f64().abs());
        let text = exact().unwrap_or_else(near);
        let (whole, fraction) = text.split_once('.').unwrap_or((&text, ""));
        let fraction = if places == 0 { "" } else { fraction };
        (whole.to_owned(), fraction.to_owned())
    }
}

/// Never zero, unless both are.
fn gcd(one: i128, other: i128) -> Option<i128> {
    let (mut one, mut other) = (one.checked_abs()?, other.checked_abs()?);
    while other != 0 {
        (one, other) = (other, one % other);
    }
    Some(one.max(1))
}
