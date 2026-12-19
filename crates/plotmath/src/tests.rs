extern crate std;

use super::*;
use alloc::vec;
use core::f64::consts::PI;

fn val(text: &str, x: f64) -> f64 {
    let e = parse(text).unwrap_or_else(|e| panic!("{}: {:?}", text, e));
    eval(&e, x, &Ctx { angle: Angle::Radians, fns: &[] })
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * (1.0 + b.abs())
}

#[test]
fn reading_and_working_out() {
    assert_eq!(val("1 + 2 * 3", 0.0), 7.0);
    assert_eq!(val("2x^2 - 3", 2.0), 5.0);
    assert_eq!(val("-x^2", 3.0), -9.0);
    assert_eq!(val("-2^2", 0.0), -4.0);
    assert_eq!(val("2^3^2", 0.0), 512.0);
    assert_eq!(val("2^-1", 0.0), 0.5);
    assert_eq!(val("(x+1)(x-1)", 3.0), 8.0);
    assert_eq!(val("x(x+1)", 2.0), 6.0);
    assert_eq!(val("3!", 0.0), 6.0);
    assert!(close(val("0.5!", 0.0), PI.sqrt() / 2.0));
    assert!(close(val("2pi", 0.0), 2.0 * PI));
    assert!(close(val("2πx", 1.0), 2.0 * PI));
    assert!(close(val("xsin(x)", PI / 2.0), PI / 2.0));
    assert!(close(val("sin x", PI / 2.0), 1.0));
    assert!(close(val("sin 2x", PI / 4.0), 1.0));
    assert!(close(val("sin x + 1", PI / 2.0), 2.0));
    assert!(close(val("x sin x cos x", PI / 4.0), PI / 8.0));
    assert!(close(val("sin(x)cos(x)", PI / 4.0), 0.5));
    assert_eq!(val("√(x+5)", 4.0), 3.0);
    assert_eq!(val("√x", 9.0), 3.0);
    assert_eq!(val("x²", 3.0), 9.0);
    assert_eq!(val("1.5e3", 0.0), 1500.0);
    assert!(close(val("2e", 0.0), 2.0 * core::f64::consts::E));
    assert_eq!(val("x^(1/3)", -8.0), -2.0);
    assert_eq!(val("root(x, 3)", -27.0), -3.0);
    assert!(val("x^(1/2)", -4.0).is_nan());
    assert_eq!(val("log(1000)", 0.0), 3.0);
    assert!(close(val("log(8, 2)", 0.0), 3.0));
    assert_eq!(val("mod(-7, 3)", 0.0), 2.0);
    assert_eq!(val("max(x, 2)", 5.0), 5.0);
    assert!(val("1/x", 0.0).is_nan());
    assert!(val("ln(x)", -1.0).is_nan());
    assert_eq!(val("3 × 4 ÷ 2 − 1", 0.0), 5.0);
    assert_eq!(val("sin(pi)", 0.0), 0.0);
    // degrees
    let deg = Ctx { angle: Angle::Degrees, fns: &[] };
    assert_eq!(eval(&parse("sin(x)").unwrap(), 30.0, &deg), 0.49999999999999994_f64.max(eval(&parse("sin(x)").unwrap(), 30.0, &deg)));
    assert!(close(eval(&parse("sin(x)").unwrap(), 30.0, &deg), 0.5));
    assert!(close(eval(&parse("atan(1)").unwrap(), 0.0, &deg), 45.0));
    assert!(eval(&parse("tan(x)").unwrap(), 90.0, &deg).is_nan());
}

#[test]
fn mistakes() {
    let why = |t: &str| parse(t).unwrap_err();
    assert_eq!(why("(x+1").why, "A \")\" is missing");
    assert_eq!(why("(x+1").at, 0);
    assert_eq!(why("x+").why, "Something is missing at the end");
    assert_eq!(why("").why, "Write a function of x");
    assert_eq!(why("foo(x)"), Error { at: 0, why: "Unknown name \"foo\"".into() });
    assert_eq!(why("x + qq").at, 4);
    assert_eq!(why("x)").why, "A \")\" with no \"(\"");
    assert_eq!(why("*x").why, "Something is missing before \"*\"");
    assert_eq!(why("max(1)").why, "A \",\" and a second number are missing");
    assert_eq!(why("x $ 2").why, "\"$\" is not used here");
    assert_eq!(why("sin").why, "What is it of?");
}

#[test]
fn functions_using_others() {
    let fns = vec![Some(parse("x^2").unwrap()), Some(parse("y1(x+1) + y1").unwrap()), None];
    let c = Ctx { angle: Angle::Radians, fns: &fns };
    assert_eq!(eval(fns[1].as_ref().unwrap(), 2.0, &c), 13.0);
    assert!(eval(&parse("y3").unwrap(), 1.0, &c).is_nan());
    assert_eq!(circular(&fns), None);
    let loop_ = vec![Some(parse("y2 + 1").unwrap()), Some(parse("y1").unwrap())];
    assert_eq!(circular(&loop_), Some(0));
    let c = Ctx { angle: Angle::Radians, fns: &loop_ };
    assert!(eval(loop_[0].as_ref().unwrap(), 1.0, &c).is_nan());
}

#[test]
fn numbers_shown() {
    assert_eq!(fmt(3.0), "3");
    assert_eq!(fmt(-2.5), "-2.5");
    assert_eq!(fmt(PI), "3.14159");
    assert_eq!(fmt(1.0 / 3.0), "0.333333");
    assert_eq!(fmt(123456.7), "123457");
    assert_eq!(fmt(12345678.0), "1.2346E7");
    assert_eq!(fmt(0.00001234), "1.234E-5");
    assert_eq!(fmt(-1e-13), "0");
    assert_eq!(fmt(f64::NAN), "-");
    assert_eq!(fmt(9.99999e6), "9999990");
    assert_eq!(fmt(999999.7), "1000000");
    assert_eq!(fmt_digits(-0.909297, 4), "-0.9093");
    assert_eq!(fmt_digits(2.0 / 3.0, 4), "0.6667");
    assert_eq!(fmt_digits(-4.0 / 3.0, 4), "-1.333");
    assert_eq!(fmt_digits(99.996, 4), "100");
    assert_eq!(fmt_digits(123456.0, 4), "123456");
    assert_eq!(fmt_digits(1.0e9, 4), "1E9");
    assert_eq!(nice_step(20.0, 10.0), 2.0);
    assert_eq!(nice_step(7.0, 10.0), 1.0);
    assert_eq!(nice_step(0.3, 6.0), 0.05);
    assert_eq!(nice_step(1000.0, 4.0), 500.0);
}

#[test]
fn finding() {
    let f = |x: f64| x * x - 2.0;
    let z = zeros(&f, -10.0, 10.0);
    assert_eq!(z.len(), 2);
    assert!(close(z[1], 2f64.sqrt()) && close(z[0], -(2f64.sqrt())));
    let s = |x: f64| x.sin();
    let z = zeros(&s, -10.0, 10.0);
    assert_eq!(z.len(), 7, "{:?}", z);
    assert_eq!(z[3], 0.0);
    // tan's asymptotes are not zeros
    let t = |x: f64| x.tan();
    assert_eq!(zeros(&t, -2.0, 2.0), vec![0.0]);
    let r = |x: f64| if x == 0.0 { f64::NAN } else { 1.0 / x };
    assert!(zeros(&r, -5.0, 5.0).is_empty());
    // touching: x² at 0, (x-3)² at 3
    let sq = |x: f64| (x - 3.0) * (x - 3.0);
    let z = zeros(&sq, -10.0, 10.0);
    assert_eq!(z.len(), 1);
    assert!((z[0] - 3.0).abs() < 1e-4, "{:?}", z);
    // highest and lowest points
    let hi = extremes(&s, -4.0, 4.0, true);
    assert_eq!(hi.len(), 1); // -3π/2 is outside
    assert!((hi[0].0 - PI / 2.0).abs() < 1e-6 && close(hi[0].1, 1.0));
    let lo = extremes(&f, -10.0, 10.0, false);
    assert_eq!(lo, vec![(0.0, -2.0)]);
    assert!(extremes(&|x: f64| x, -1.0, 1.0, true).is_empty());
    assert!(extremes(&t, -3.0, 3.0, true).is_empty());
    // meeting
    let m = meets(&|x: f64| x, &|x: f64| x * x, -5.0, 5.0);
    assert_eq!(m, vec![(0.0, 0.0), (1.0, 1.0)]);
    // area and slope
    assert!(close(integral(&|x: f64| x * x, 0.0, 3.0), 9.0));
    assert!(close(integral(&s, 0.0, PI), 2.0));
    assert!(integral(&r, -1.0, 1.0).is_nan());
    assert!((slope(&s, 0.0) - 1.0).abs() < 1e-9);
    assert!((slope(&f, 3.0) - 6.0).abs() < 1e-9);
    assert!(slope(&|x: f64| x.abs(), 0.0).is_nan());
}

#[test]
fn graphs() {
    let v = View { xmin: -10.0, xmax: 10.0, ymin: -5.0, ymax: 5.0 };
    assert_eq!(v.px(0.0, 201), 100.0);
    assert_eq!(v.py(5.0, 101), 0.0);
    assert_eq!(v.x_at(200.0, 201), 10.0);
    let z = v.zoom(2.0, 0.0, 0.0);
    assert_eq!((z.xmin, z.xmax, z.ymin, z.ymax), (-5.0, 5.0, -2.5, 2.5));
    let p = v.pan(10.0, 0.0, 201, 101);
    assert_eq!((p.xmin, p.xmax), (-11.0, 9.0));
    assert_eq!(View::standard(240, 200).ymax, 8.5);
    // a line: one piece; tan: pieces between its asymptotes; 1/x: two
    let one = polylines(&|x: f64| x, &v, 201, 101);
    assert_eq!(one.len(), 1);
    assert_eq!(one[0].len(), 201);
    let tan = polylines(&|x: f64| x.tan(), &v, 201, 101);
    assert_eq!(tan.len(), 7, "{}", tan.len());
    let inv = polylines(&|x: f64| if x == 0.0 { f64::NAN } else { 1.0 / x }, &v, 201, 101);
    assert_eq!(inv.len(), 2);
    // a steep but whole line stays one piece
    assert_eq!(polylines(&|x: f64| 50.0 * x, &v, 201, 101).len(), 1);
    let c = clip(-10.0, 50.0, 300.0, 50.0, 201.0, 101.0).unwrap();
    assert!(c.0 == 0.0 && c.1 == 50.0 && (c.2 - 200.0).abs() < 1e-9 && c.3 == 50.0);
    assert_eq!(clip(-10.0, -10.0, -1.0, -5.0, 201.0, 101.0), None);
    let fit = fit_y(&[&|x: f64| x * x], -2.0, 2.0).unwrap();
    assert!(fit.0 < 0.0 && fit.0 > -1.0 && fit.1 > 4.0 && fit.1 < 5.0, "{:?}", fit);
    let fit = fit_y(&[&|x: f64| x.tan()], -3.0, 3.0).unwrap();
    assert!(fit.1 < 1000.0, "{:?}", fit);
    assert_eq!(fit_y(&[&|_x: f64| 3.0], 0.0, 1.0), Some((0.0, 6.0)));
    assert_eq!(fit_y(&[&|x: f64| (-1.0 - x * x).sqrt()], 0.0, 1.0), None);
}

#[test]
fn the_file() {
    let text = "y1 on sin(x)\ny3 off x^2 - 2\nwindow -5 5 -3 3\nangle degrees\ngrid yes\ntable -2 0.5\nsomething else\n";
    let d = parse_doc(text, 240, 200);
    assert_eq!(d.text[0], "sin(x)");
    assert_eq!(d.text[2], "x^2 - 2");
    assert!(d.on[0] && !d.on[2] && d.on[1]);
    assert_eq!(d.view, View { xmin: -5.0, xmax: 5.0, ymin: -3.0, ymax: 3.0 });
    assert_eq!(d.angle, Angle::Degrees);
    assert!(d.grid);
    assert_eq!(d.table, (-2.0, 0.5));
    assert_eq!(parse_doc(&doc_text(&d), 240, 200), d);
    // a bad window is not taken
    assert_eq!(parse_doc("window 5 -5 1 2", 240, 200).view, View::standard(240, 200));
}
