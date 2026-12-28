fn main() {
    lbf_build::Resources {
        product: "LBF Clock",
        description: "LBF Clock — clock and calendar with Jalali, Hijri and Gregorian dates",
        icon: Some("res/app.ico"),
        manifest: true,
    }
    .compile();
}
