use super::*;
fn hair(sc: &mut Scene, name: &str, base: V) -> usize {
    sc.texture(name, 512, 168, 0.46, |u, v| {
        let a = u * TAU;
        let w = a + 0.02 * (8. * v + a * 4.).sin() + 0.009 * (12. * v - 7. * a).sin();
        let fleck = (w * 99. + 5. * v).sin() + (w * 151. - 8. * v).cos();
        let ridge = (w * 17. + 2. * v).sin() + 0.6 * (w * 27. - 1.4 * v).cos();
        let value = 0.98 + 0.063 * ridge + 0.03 * fleck + 0.049 * (w * 47. + 5. * v).cos();
        base * value + p(14., 9., 3.) * (ridge * 0.67).max(0.).powi(4)
    })
}
pub fn dress(sc: &mut Scene) {
    let mahogany = hair(sc, "Coffee", p(79., 25., 27.));
    let auburn = hair(sc, "Chestnut", p(135., 47., 26.));
    let copper = hair(sc, "Cinnamon", p(159., 56., 28.));
    let caramel = hair(sc, "Amber", p(164., 63., 28.));
    let shade = hair(sc, "Russet", p(107., 35., 27.));
    let gold = sc.material("Brass", 0xffbd51, 0.28, 0.76);
    let gem = sc.material("SeaGlass", 0x00a8a3, 0.21, 0.28);
    let pearl = sc.material("Cream", 0xffe0aa, 0.27, 0.16);
    // Hairline curves down behind both temples, leaving the forehead open.
    sc.grid("Crown", shade, 124, 48, false, |u, v| {
        let a = (u - 0.5) * TAU;
        let start = -1.51 + 2.09 * smooth((a.cos() + 0.33) / 1.28) - 0.075 * (a * 3.).sin();
        let th = start + (PI * 0.5 - start) * v;
        let (y, w) = th.sin_cos();
        let (s, c) = a.sin_cos();
        (p(95. * w * s, 10. + 113. * y, -7. + 102. * w * c), [u, v])
    });
    sc.oval(
        "Undercoat",
        mahogany,
        p(0., 9., -51.),
        p(84., 104., 57.),
        72,
    );
    // Sculpted bob with separate overlapping waves along the nape.
    for i in 0..15 {
        let a = (i as f32 - 7.) * 0.228;
        let (s, c) = a.sin_cos();
        let offset = 10. * (i as f32 * 13.8).sin();
        let dx = 11. * (i as f32 * 0.84).cos();
        sc.strand(
            "Nape",
            [shade, auburn, shade, mahogany, auburn][i % 5],
            &[
                [s * 22., 113., -31. - 22. * c, 11., 9.],
                [s * 68., 87., -32. - 64. * c, 22., 18.],
                [s * 88. + dx, 43., -28. - 75. * c + 0.58 * offset, 24., 23.],
                [s * 91. - dx, -9., -29. - 79. * c - 0.42 * offset, 26., 23.],
                [s * 83. - dx, -49. + offset, -22. - 80. * c, 23., 24.],
                [s * 96. + dx, -76. + offset, -15. - 74. * c, 21., 19.],
                [s * 95. + dx, -97. + offset, -15. - 65. * c, 15., 13.],
                [s * 88., -107. + offset, -10. - 61. * c, 2., 1.],
            ],
            p(s, 0., -c),
            36,
            53,
            1.,
        );
    }
    // Voluminous swept locks from the side part down to each temple.
    for i in 0..5 {
        let k = i as f32;
        let wave = (k * 2.46).sin() * 6.8;
        let m = [copper, auburn, caramel, auburn, shade][i];
        sc.strand(
            "Sweep",
            m,
            &[
                [31. + k * 2., 74. + 7. * k, 69. - k * 16., 6., 5.],
                [7. - k * 2., 88. + 6.6 * k + wave, 90. - k * 16., 20., 16.],
                [
                    -28. - k * 3.,
                    86. + 7.4 * k - wave * 0.64,
                    92. - k * 16.,
                    21.,
                    17.,
                ],
                [
                    -61. - k * 1.7,
                    67. + 8.8 * k + wave,
                    78. - k * 15.,
                    21.,
                    15.,
                ],
                [-80. - k * 2.2, 38. + 10. * k, 55. - k * 14., 19., 17.],
                [-85. - k * 2.2, 7. + 7. * k, 32. - k * 13., 14., 13.],
                [-83. - k * 2., -19. + 3. * k, 26. - k * 13., 5., 6.],
            ],
            V::Z,
            46,
            52,
            1.,
        );
        sc.strand(
            "Temple",
            [auburn, copper, auburn, shade, mahogany][i],
            &[
                [23. + k * 2., 74. + 6. * k, 73. - k * 15., 7., 5.],
                [44. + 3. * k, 82. + 6.5 * k + wave, 79. - k * 15., 17., 13.],
                [69., 63. + 7. * k - wave * 0.68, 66. - k * 15., 18., 14.],
                [
                    81. + k * 2. + 0.55 * wave,
                    40. + 6. * k,
                    47. - k * 14.,
                    16.,
                    14.,
                ],
                [90. + k * 2., 21. + 3. * k, 20. - k * 13., 15., 13.],
                [94. + k * 2., 1., -4. - k * 11., 4., 3.],
            ],
            V::Z,
            44,
            47,
            1.,
        );
    }
    sc.strand(
        "Fringe",
        auburn,
        &[
            [30., 73., 75., 4., 6.],
            [17., 77., 87., 13., 11.],
            [-5., 68., 98., 14., 11.],
            [-35., 54., 97., 12., 10.],
            [-60., 47., 78., 10., 9.],
            [-75., 34., 64., 6., 7.],
            [-80., 8., 54., 0.1, 0.1],
        ],
        V::Z,
        48,
        58,
        1.,
    );
    sc.strand(
        "Fringe",
        caramel,
        &[
            [24., 83., 81., 0.4, 0.4],
            [12., 80., 99., 5., 4.],
            [-7., 69., 108., 7., 4.5],
            [-34., 58., 104., 5., 5.],
            [-55., 49., 89., 1.4, 2.],
            [-73., 35., 70., 0.04, 0.04],
        ],
        V::Z,
        26,
        46,
        1.,
    );
    sc.strand(
        "Curl",
        copper,
        &[
            [-31., 86., 85., 1., 2.],
            [-55., 74., 86., 8., 9.],
            [-75., 50., 73., 14., 13.],
            [-88., 18., 53., 15., 16.],
            [-83., -7., 42., 12., 12.],
            [-77., -30., 33., 10., 10.],
            [-87., -48., 30., 9., 8.],
            [-99., -55., 34., 5.5, 5.],
            [-106., -47., 36., 2., 2.],
            [-102., -40., 36., 0.02, 0.02],
        ],
        V::Z,
        48,
        64,
        1.,
    );
    sc.strand(
        "Curl",
        copper,
        &[
            [46., 77., 73., 2., 2.],
            [65., 62., 78., 9., 9.],
            [78., 38., 62., 12., 11.],
            [80., 10., 45., 10., 9.],
            [76., -6., 40., 7., 7.],
            [77., -20., 38., 3., 3.],
            [83., -25., 38., 0.02, 0.02],
        ],
        V::Z,
        38,
        44,
        1.,
    );
    // The finer silhouette strands carry the flow across the temple locks.
    sc.strand(
        "Wisp",
        auburn,
        &[
            [35., 82., 80., 0.15, 0.5],
            [54., 65., 89., 2.8, 3.1],
            [69., 44., 77., 3.4, 3.9],
            [72., 22., 62., 2.2, 2.7],
            [70., 6., 53., 1.6, 1.7],
            [73., -13., 46., 0.06, 0.06],
        ],
        V::Z,
        14,
        48,
        0.,
    );
    sc.strand(
        "Wisp",
        caramel,
        &[
            [-5., 77., 95., 1., 1.],
            [-37., 66., 100., 4., 3.6],
            [-62., 57., 89., 5., 4.6],
            [-77., 41., 77., 4.4, 4.5],
            [-87., 17., 67., 3., 3.5],
            [-86., -3., 59., 0.03, 0.03],
        ],
        V::Z,
        18,
        48,
        0.,
    );
    sc.strand(
        "Tendril",
        auburn,
        &[
            [-66., 49., 74., 1.7, 2.],
            [-75., 32., 66., 3.6, 3.4],
            [-78., 6., 60., 3., 3.2],
            [-72., -14., 53., 2., 2.],
            [-70., -34., 46., 1.5, 1.6],
            [-78., -45., 44., 0.03, 0.03],
        ],
        V::Z,
        16,
        54,
        0.,
    );
    for s in [-1., 1.] {
        // The hair behind the ear turns from the temple to the nape.
        // Keep the width axis in the profile plane as the locks curl under.
        sc.strand(
            "SideWave",
            auburn,
            &[
                [70. * s, 84., 43., 3., 3.],
                [92. * s, 62., 27., 13., 11.],
                [104. * s, 41., 9., 15., 12.],
                [110. * s, 19., -10., 16., 12.],
                [109. * s, -8., -16., 15., 13.],
                [103. * s, -37., -9., 14., 12.],
                [105. * s, -64., -14., 10., 9.],
                [109. * s, -75., -24., 3., 5.],
                [102. * s, -74., -31., 0.1, 0.1],
            ],
            V::X,
            42,
            68,
            1.,
        );
        sc.strand(
            "SideWave",
            shade,
            &[
                [29. * s, 107., -21., 6., 7.],
                [76. * s, 88., -28., 24., 18.],
                [98. * s, 60., -44., 23., 16.],
                [107. * s, 32., -53., 24., 15.],
                [108. * s, 2., -51., 23., 16.],
                [106. * s, -34., -40., 22., 15.],
                [101. * s, -60., -41., 17., 14.],
                [104. * s, -76., -53., 12., 11.],
                [100. * s, -77., -64., 2., 2.],
            ],
            V::X,
            42,
            64,
            1.,
        );
        sc.strand(
            "Waves",
            auburn,
            &[
                [92. * s, 29., -12., 8., 11.],
                [100. * s, 1., -14., 17., 18.],
                [94. * s, -32., -9., 18., 16.],
                [91. * s, -56., 0., 15., 16.],
                [105. * s, -76., 8., 12., 14.],
                [103. * s, -88., 12., 8., 9.],
                [89. * s, -91., 13., 4., 6.],
                [82. * s, -81., 10., 0.01, 0.01],
            ],
            V::Z,
            40,
            64,
            1.,
        );
        sc.strand(
            "WaveEnd",
            copper,
            &[
                [80. * s, -9., -21., 5., 7.],
                [79. * s, -29., -12., 16., 14.],
                [76. * s, -50., -4., 16., 14.],
                [69. * s, -71., 5., 13., 12.],
                [71. * s, -90., 8., 7., 8.],
                [85. * s, -98., 6., 0.02, 0.02],
            ],
            V::Z,
            40,
            56,
            1.,
        );
        let x = 85. * s;
        sc.oval("Stud", gold, p(x, -28., 20.), V::splat(4.9), 24);
        sc.oval("StudStone", pearl, p(x, -28., 23.), V::splat(3.35), 24);
        sc.strand(
            "Chain",
            gold,
            &[
                [x, -29., 21., 0.9, 0.9],
                [x, -34., 22., 0.85, 0.85],
                [x, -40., 23., 0.8, 0.8],
            ],
            V::Z,
            10,
            9,
            0.,
        );
        sc.oval("Bead", gold, p(x, -38., 23.), V::splat(2.1), 16);
        for (size, mat, z) in [(1., gold, 23.), (0.83, gem, 24.5)] {
            sc.grid("Earring", mat, 32, 22, false, |u, v| {
                let (a, b) = (TAU * u).sin_cos();
                let w = 5.3 * size * (PI * v).sin().max(0.).sqrt() * (1.35 - v);
                (
                    p(x + a * w, -47. + (v - 0.5) * 17.8 * size, z + b * w * 0.67),
                    [u, v],
                )
            });
        }
    }
    // A little brass starfish hairpin and sea-glass center.
    let c = p(72., 55., 88.);
    for i in 0..5 {
        let (x, y) = (i as f32 * TAU / 5. + 0.42).sin_cos();
        let d = p(x, y, -0.52 * x - 0.23 * y);
        let key = |t: f32, r: f32| {
            let a = c + d * t;
            [a.x, a.y, a.z, r, r * 0.65]
        };
        sc.strand(
            "Star",
            gold,
            &[key(0., 2.3), key(5., 3.6), key(11., 1.7), key(15., 0.42)],
            V::Z,
            14,
            18,
            0.,
        );
    }
    sc.oval("Pin", gold, c - p(0., 0., 5.), p(3., 3., 12.), 24);
    sc.oval("StarCenter", gold, c, V::splat(6.), 26);
    sc.oval("StarStone", gem, c + p(0., 0.8, 3.7), V::splat(4.6), 26);
    let fabric = sc.material("Velvet", 0x075566, 0.54, 0.);
    let aqua = sc.material("Silk", 0x098e93, 0.46, 0.);
    sc.grid("Bodice", fabric, 128, 48, false, |u, v| {
        let [w, y, d] = spline(
            &[
                [124., -211., 57.],
                [133., -181., 62.],
                [130., -160., 59.],
                [110., -143., 55.],
                [76., -132., 51.],
                [49., -121., 39.],
                [25., -103., 24.],
            ],
            v,
        );
        let (s, t) = (TAU * u).sin_cos();
        (p(s * w, y, -4. + d * t), [u, v])
    });
    for (mat, h, w) in [
        (aqua, -115., 11.),
        (gold, -104., 1.26),
        (gold, -107., 0.68),
        (gold, -125., 1.05),
    ] {
        sc.grid("Collar", mat, 112, 12, false, |u, v| {
            let (a, b) = (TAU * u).sin_cos();
            let y = h + (v - 0.5) * w * 2. - 7. * b.powi(5);
            let r = 30.
                + (-104. - y) * 1.72
                + 0.5 * (PI * v).sin()
                + if mat == gold { 1.6 } else { 0. };
            (p(a * r, y, -4. + (r * 0.53 + 14.) * b), [u, v])
        });
    }
}
