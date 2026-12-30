<div align="center">
    <img src="assets/Math.png" width=160 height=160>
</div>

# math

Trigonometry, roots and rounding for [Side](../../README.md), written in pure `.side` with no external dependencies.

## Install

```sh
side pkg add math https://github.com/dmkuzin2011-code/Side.git
```

Or from a local checkout of the repository:

```sh
side pkg add math ./packages/math
```

`#include super::math` then loads the module from `.venv/`.

## Usage

```side
#include super::math

set angle = math_pi() / 6.0;
print(math_sin($angle), math_cos($angle), math_tan($angle), math_cot($angle));
print(math_sqrt(2.0), math_rsqrt(4.0), math_hypot(3.0, 4.0));
print(math_trunc(-2.7), math_floor(-2.7), math_ceil(-2.7), math_round(-2.5), math_frac(-2.7));
```

Output:

```
0.49999999999999994 0.8660254037844386 0.5773502691896257 1.7320508075688774
1.414213562373095 0.4999978542327881 5.0
-2.0 -3.0 -2.0 -3.0 -0.7000000000000002
```

## API

### Constants

| Function | Value |
| --- | --- |
| `math_pi()` | `3.141592653589793` |
| `math_tau()` | `6.283185307179586` |
| `math_e()` | `2.718281828459045` |

### Trigonometry

| Function | Description |
| --- | --- |
| `math_sin(x)` | sine, `x` in radians |
| `math_cos(x)` | cosine |
| `math_tan(x)` | tangent, `math_sin(x) / math_cos(x)` |
| `math_cot(x)` | cotangent, `math_cos(x) / math_sin(x)`; returns `inf` where `sin(x) == 0` |

`sin` and `cos` reduce the angle by the period `2*pi`, fold it into `[-pi/2, pi/2]` (for `cos` the fold flips the sign) and sum a Taylor series of 14–15 terms. That gives double precision (~1e-14) for `|x|` up to about `1e6`; for larger angles the reduction itself loses precision, like any series-based implementation.

### Roots

| Function | Description |
| --- | --- |
| `math_sqrt(x)` | square root; `NaN` for `x < 0` |
| `math_rsqrt(x)` | **Quake III fast inverse square root**: `0x5f3759df` bit trick in single precision (via a 4-byte `Buffer`) plus two Newton iterations; ~0.005% error for `x` in the `float32` normal range |
| `math_hypot(a, b)` | `sqrt(a*a + b*b)` |

### Rounding and helpers

| Function | Description |
| --- | --- |
| `math_trunc(x)` | drops the fractional part toward zero: `-2.7 -> -2.0` |
| `math_floor(x)` | largest integer `<= x` |
| `math_ceil(x)` | smallest integer `>= x` |
| `math_round(x)` | nearest integer, halves away from zero |
| `math_frac(x)` | `x - math_trunc(x)`, keeps the sign |
| `math_abs(x)` | absolute value (works for ints too) |
| `math_min(a, b)`, `math_max(a, b)` | smaller / larger value (ints or floats) |
| `math_nan()`, `math_inf()`, `math_is_nan(x)`, `math_is_finite(x)` | IEEE special values |

`NaN` and `inf` are built from their `float64` bit patterns through a `Buffer`, so the package needs no FFI and works on every platform.

## Package layout

```
math/
  side.toml     # [package] name, version, description
  math.side     # entry point: math_* functions
  assets/
    Math.png    # module icon
  README.md
```
