module post(x, y, height = 16) {
    translate([x, y, 0]) {
        cylinder(h = height, r1 = 4, r2 = 2.5);
        translate([0, 0, height])
            sphere(r = 3);
    }
}

union() {
    cube([34, 14, 3], center = true);
    for (i = [-1 : 1]) {
        post(i * 11, 0, 12);
    }
}
