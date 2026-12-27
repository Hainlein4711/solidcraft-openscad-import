// The usual rounded plate: a hull of four round posts.
module plate(w, d, h, r) {
    hull() for (x = [r, w - r], y = [r, d - r]) translate([x, y]) cylinder(r = r, h = h);
}
difference() {
    plate(50, 30, 5, 5);
    translate([25, 15, -1]) cylinder(d = 8, h = 7);
}
