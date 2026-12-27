package dev.chelauncher.vanilla;

import java.io.BufferedReader;
import java.io.File;
import java.io.InputStreamReader;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.security.ProtectionDomain;
import java.util.HashMap;
import java.util.Map;

/** An opt-in startup agent. Never attaches to another process or modifies a jar. */
public final class Optimizer implements ClassFileTransformer {
    private final String version;
    private final Map<String, String[]> targets = new HashMap<>();

    private Optimizer(String version) {
        this.version = version;
    }

    public static void premain(String args, Instrumentation instrumentation) {
        try {
            String[] options = args.split(",");
            boolean optimize = "optimize".equals(options[1]);
            boolean measure = Boolean.getBoolean("chelauncher.frames") && System.getenv("CHELAUNCHER_FRAME_FILE") != null;
            Optimizer agent = new Optimizer(options[0]);
            try (BufferedReader input = new BufferedReader(new InputStreamReader(
                    Optimizer.class.getResourceAsStream("profiles.txt"), StandardCharsets.US_ASCII))) {
                boolean selected = false;
                for (String line; (line = input.readLine()) != null;) {
                    String[] rule = line.split(" ");
                    if ("game".equals(rule[0])) {
                        selected = agent.version.equals(rule[1]);
                    } else if (selected && rule.length >= 4 && ("frames".equals(rule[0]) ? measure : optimize)) {
                        agent.targets.put(rule[1], rule);
                    }
                }
            }
            if (!agent.targets.isEmpty()) {
                // Initialize helpers before registering the transformer.
                MessageDigest.getInstance("SHA-256");
                if (measure) Frames.install();
                instrumentation.addTransformer(agent);
                System.err.println("[Chelauncher] Vanilla " + agent.version + " " + options[1]
                        + (measure ? " + frame statistics" : ""));
            }
        } catch (Exception | LinkageError error) {
            System.err.println("[Chelauncher] Vanilla optimizer skipped: " + error);
        }
    }

    @Override
    public byte[] transform(ClassLoader loader, String name, Class<?> previous,
                            ProtectionDomain domain, byte[] input) {
        String[] rule = targets.get(name);
        if (rule == null || previous != null || loader != ClassLoader.getSystemClassLoader()) return null;
        try {
            if (domain == null || domain.getCodeSource() == null) return null;
            File origin = new File(domain.getCodeSource().getLocation().toURI());
            if (!origin.getName().equals(version + ".jar") || !matches(rule[2], input)) {
                System.err.println("[Chelauncher] Unrecognized class, keeping original: " + name);
                return null;
            }
            byte[] updated = Patches.apply(input, rule);
            if (updated != null) {
                System.err.println("[Chelauncher] Applied " + rule[0] + " to " + name);
            }
            return updated;
        } catch (Exception | LinkageError error) {
            System.err.println("[Chelauncher] Keeping original " + name + ": " + error);
            return null;
        }
    }

    static boolean matches(String expected, byte[] input) throws Exception {
        byte[] digest = MessageDigest.getInstance("SHA-256").digest(input);
        if (expected.length() != digest.length * 2) return false;
        for (int i = 0; i < digest.length; i++) {
            int high = Character.digit(expected.charAt(i * 2), 16);
            int low = Character.digit(expected.charAt(i * 2 + 1), 16);
            if (high < 0 || low < 0 || (digest[i] & 255) != high * 16 + low) return false;
        }
        return true;
    }
}
