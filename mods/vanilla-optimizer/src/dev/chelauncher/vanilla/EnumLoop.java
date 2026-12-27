package dev.chelauncher.vanilla;

import java.lang.invoke.CallSite;
import java.lang.invoke.ConstantCallSite;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;

/** Java 8 equivalent of the dynamic constant used by newer renderers. */
public final class EnumLoop {
    private EnumLoop() {}

    // One array per enum class, only exposed to verified read-only loops.
    private static final ClassValue<Object> ARRAYS = new ClassValue<Object>() {
        @Override protected Object computeValue(Class<?> type) {
            Object[] values = type.getEnumConstants();
            if (values == null) throw new IllegalArgumentException("Expected an enum");
            return values;
        }
    };

    public static Object legacy(Class<?> type) {
        return ARRAYS.get(type);
    }

    public static CallSite bootstrap(MethodHandles.Lookup lookup, String name, MethodType type,
                                     MethodHandle supplier) throws Throwable {
        Class<?> array = type.returnType();
        if (!"chelauncherValues".equals(name) || !supplier.type().equals(type)
                || type.parameterCount() != 0 || !array.isArray() || !array.getComponentType().isEnum()) {
            throw new IllegalArgumentException("Expected a no-argument enum values method");
        }
        return new ConstantCallSite(MethodHandles.constant(array, supplier.invoke()));
    }
}
