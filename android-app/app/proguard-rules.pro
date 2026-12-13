# JNA + UniFFI generated bindings: keep reflective entry points.
-keep class com.sun.jna.** { *; }
-dontwarn com.sun.jna.**
-keep class uniffi.kdcore.** { *; }
