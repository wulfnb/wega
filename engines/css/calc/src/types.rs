//! The numeric type of a calculation and the calc types it can resolve to.
//!
//! Ported from Stylo `typed_om/numeric_type.rs` and the `CalcType` enum of
//! `values/generics/calc.rs` (MPL-2.0).

/// A base type of a numeric value (Stylo `NumericBaseType`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum BaseType {
    Length,
    Angle,
    Time,
    Frequency,
    Resolution,
    Flex,
    Percent,
}

const COUNT: usize = 7;

const ALL: [BaseType; COUNT] = [
    BaseType::Length,
    BaseType::Angle,
    BaseType::Time,
    BaseType::Frequency,
    BaseType::Resolution,
    BaseType::Flex,
    BaseType::Percent,
];

const ALL_EXCEPT_PERCENT: [BaseType; COUNT - 1] = [
    BaseType::Length,
    BaseType::Angle,
    BaseType::Time,
    BaseType::Frequency,
    BaseType::Resolution,
    BaseType::Flex,
];

/// The non-mixed types a math function can return (Stylo `CalcType`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CalcType {
    Length,
    Percentage,
    Angle,
    Time,
    Resolution,
    Number,
}

/// A CSS numeric type: base-type exponents plus an optional percent hint.
/// <https://drafts.css-houdini.org/css-typed-om-1/#numeric-typing>
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct NumericType {
    exponents: [i32; COUNT],
    percent_hint: Option<BaseType>,
}

impl NumericType {
    /// The type of a `<number>`.
    pub(crate) fn number() -> Self {
        Self {
            exponents: [0; COUNT],
            percent_hint: None,
        }
    }

    fn with_base_type(base: BaseType) -> Self {
        let mut result = Self::number();
        result.exponents[base as usize] = 1;
        result
    }

    pub(crate) fn percent() -> Self {
        Self::with_base_type(BaseType::Percent)
    }

    pub(crate) fn length() -> Self {
        Self::with_base_type(BaseType::Length)
    }

    pub(crate) fn angle() -> Self {
        Self::with_base_type(BaseType::Angle)
    }

    pub(crate) fn time() -> Self {
        Self::with_base_type(BaseType::Time)
    }

    pub(crate) fn resolution() -> Self {
        Self::with_base_type(BaseType::Resolution)
    }

    pub(crate) fn with_percent_hint(mut self, hint: BaseType) -> Self {
        self.apply_percent_hint(hint);
        self
    }

    pub(crate) fn percent_hint(&self) -> Option<BaseType> {
        self.percent_hint
    }

    fn exponent(&self, base: BaseType) -> i32 {
        self.exponents[base as usize]
    }

    fn non_zero_count(&self) -> usize {
        self.exponents.iter().filter(|e| **e != 0).count()
    }

    fn non_zero_except_percent_count(&self) -> usize {
        ALL_EXCEPT_PERCENT
            .iter()
            .filter(|b| self.exponent(**b) != 0)
            .count()
    }

    pub(crate) fn invert(&mut self) {
        for exp in self.exponents.iter_mut() {
            *exp = -*exp;
        }
    }

    /// <https://drafts.css-houdini.org/css-typed-om-1/#apply-the-percent-hint>
    fn apply_percent_hint(&mut self, hint: BaseType) {
        if self.percent_hint.is_some() {
            return;
        }
        self.percent_hint = Some(hint);
        if hint != BaseType::Percent {
            let percent = self.exponent(BaseType::Percent);
            if percent != 0 {
                self.exponents[hint as usize] += percent;
                self.exponents[BaseType::Percent as usize] = 0;
            }
        }
    }

    /// <https://drafts.css-houdini.org/css-typed-om-1/#cssnumericvalue-add-two-types>
    pub(crate) fn add_two_types(type1: &Self, type2: &Self) -> Result<Self, ()> {
        let mut type1 = type1.clone();
        let mut type2 = type2.clone();
        match (type1.percent_hint, type2.percent_hint) {
            (Some(h1), Some(h2)) if h1 != h2 => return Err(()),
            (Some(hint), None) => type2.apply_percent_hint(hint),
            (None, Some(hint)) => type1.apply_percent_hint(hint),
            _ => {}
        }
        if type1.exponents == type2.exponents {
            return Ok(type1);
        }
        if (type1.exponent(BaseType::Percent) != 0 || type2.exponent(BaseType::Percent) != 0)
            && (type1.non_zero_except_percent_count() != 0
                || type2.non_zero_except_percent_count() != 0)
        {
            for hint in ALL_EXCEPT_PERCENT {
                let mut type1 = type1.clone();
                let mut type2 = type2.clone();
                type1.apply_percent_hint(hint);
                type2.apply_percent_hint(hint);
                if type1.exponents == type2.exponents {
                    return Ok(type1);
                }
            }
        }
        Err(())
    }

    /// <https://drafts.css-houdini.org/css-typed-om-1/#cssnumericvalue-multiply-two-types>
    pub(crate) fn multiply_two_types(type1: &Self, type2: &Self) -> Result<Self, ()> {
        let mut type1 = type1.clone();
        let mut type2 = type2.clone();
        match (type1.percent_hint, type2.percent_hint) {
            (Some(h1), Some(h2)) if h1 != h2 => return Err(()),
            (Some(hint), None) => type2.apply_percent_hint(hint),
            (None, Some(hint)) => type1.apply_percent_hint(hint),
            _ => {}
        }
        for base in ALL {
            type1.exponents[base as usize] += type2.exponent(base);
        }
        Ok(type1)
    }

    pub(crate) fn is_number(&self) -> bool {
        self.non_zero_count() == 0
    }

    /// The calc type this numeric type matches, if any.
    pub(crate) fn as_calc_type(&self) -> Result<CalcType, ()> {
        match self.non_zero_count() {
            0 => return Ok(CalcType::Number),
            1 => {}
            _ => return Err(()),
        }
        for base in ALL {
            let exponent = self.exponent(base);
            if exponent == 0 {
                continue;
            }
            if exponent != 1 {
                return Err(());
            }
            return match base {
                BaseType::Length => Ok(CalcType::Length),
                BaseType::Angle => Ok(CalcType::Angle),
                BaseType::Time => Ok(CalcType::Time),
                BaseType::Resolution => Ok(CalcType::Resolution),
                BaseType::Percent => Ok(CalcType::Percentage),
                BaseType::Frequency | BaseType::Flex => Err(()),
            };
        }
        Ok(CalcType::Number)
    }
}
