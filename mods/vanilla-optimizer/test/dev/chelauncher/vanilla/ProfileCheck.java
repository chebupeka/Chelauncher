package dev.chelauncher.vanilla;

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Paths;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;

import org.objectweb.asm.ClassReader;
import org.objectweb.asm.tree.ClassNode;
import org.objectweb.asm.tree.MethodNode;
import org.objectweb.asm.tree.analysis.Analyzer;
import org.objectweb.asm.tree.analysis.BasicVerifier;

/** Offline check for the exact local game files listed on stdin. */
public final class ProfileCheck {
    private ProfileCheck() {}

    public static void main(String[] args) throws Exception {
        BufferedReader input = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8));
        boolean candidates = args.length == 1 && args[0].equals("--candidates");
        for (String line; (line = input.readLine()) != null;) {
            String[] fields = line.split("\t");
            String[] rule = fields[1].split(" ");
            byte[] data;
            if (fields[0].endsWith(".class")) {
                data = Files.readAllBytes(Paths.get(fields[0]));
            } else {
                try (ZipFile jar = new ZipFile(fields[0])) {
                    ZipEntry entry = jar.getEntry(rule[1] + ".class");
                    data = jar.getInputStream(entry).readAllBytes();
                }
            }
            if (!Optimizer.matches(rule[2], data)) throw new AssertionError("Wrong input " + line);
            byte[] changed = Patches.apply(data, rule);
            if (changed == null && candidates) continue;
            if (changed == null) throw new AssertionError("Did not apply " + line);
            ClassNode type = new ClassNode();
            new ClassReader(changed).accept(type, ClassReader.EXPAND_FRAMES);
            for (MethodNode method : type.methods) {
                try {
                    new Analyzer<>(new BasicVerifier()).analyze(type.name, method);
                } catch (Exception error) {
                    throw new AssertionError(line + " in " + method.name + method.desc, error);
                }
            }
            System.out.println(line);
        }
    }
}
