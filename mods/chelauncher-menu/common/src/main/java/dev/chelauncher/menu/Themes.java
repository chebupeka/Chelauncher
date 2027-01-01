package dev.chelauncher.menu;

import java.util.List;
import java.util.Optional;
import java.util.function.Predicate;
import java.util.stream.Stream;

public final class Themes {
    public static final String AUTO = "auto";
    public static final Theme PRISM = new Theme("prism", 0xFFF9E5, List.of());
    private static final List<Theme> CLASSIC = List.of(
        new Theme("gears", 0xFFD579,
            List.of("create", "immersiveengineering", "createaddition", "steampowered")),
        new Theme("reactor", 0x76F8FF,
            List.of("mekanism", "ae2", "thermal", "industrialforegoing", "techreborn", "powah", "refinedstorage")),
        new Theme("arcanum", 0xE0B0FF,
            List.of("botania", "ars_nouveau", "irons_spellbooks", "bloodmagic", "occultism", "forbidden_arcanus", "malum")),
        new Theme("orbit", 0x93D6FF, List.of("ad_astra", "stellaris", "northstar")),
        new Theme("twilight", 0x86F8CE, List.of("twilightforest")),
        new Theme("skyisland", 0xFFE599, List.of("aether", "deep_aether")),
        new Theme("dungeon", 0xFFBB65,
            List.of("dungeons_arise", "betterdungeons", "cataclysm", "bosses_of_mass_destruction", "dungeoncrawl")),
        new Theme("wasteland", 0xFF9973, List.of("toughasnails", "spore", "sculkhorde")),
        new Theme("farm", 0xFFE078, List.of("farmersdelight", "croptopia", "pamhc2crops")));

    public static final List<Theme> ALL = Boolean.getBoolean("chelauncher.menu.prism")
        ? Stream.concat(CLASSIC.stream(), Stream.of(PRISM)).toList() : CLASSIC;

    private Themes() {}

    public static Optional<Theme> byId(String id) {
        return ALL.stream().filter(theme -> theme.id().equals(id)).findFirst();
    }

    /** Auto points to an actual scene. Cycling from there never repeats that scene. */
    static String adjacent(Theme shown, int direction) {
        return ALL.get(Math.floorMod(ALL.indexOf(shown) + direction, ALL.size())).id();
    }

    static Theme detect(Predicate<String> loaded) {
        if (ALL.contains(PRISM)) return PRISM;
        Theme best = ALL.get(0);
        long bestCount = 0;
        for (Theme theme : ALL) {
            long count = theme.mods().stream().filter(loaded).count();
            if (count > bestCount) {
                best = theme;
                bestCount = count;
            }
        }
        return best;
    }
}
