package p;
import java.util.*;
import lombok.*;
import lombok.experimental.*;
import lombok.extern.slf4j.*;
@Builder(toBuilder = true) class Plain { int id; @Singular List<String> names; @Singular("entry") Map<String, Integer> entries; @Builder.Default int size = 1; static int count; }
class OnConstructor<T> { T it; @Builder OnConstructor(T it, @Singular List<T> parts) { this.it = it; } }
class OnMethod { @Builder static Plain make(int first, String last) { return null; } }
@Builder(builderMethodName = "start", buildMethodName = "end", builderClassName = "Maker", setterPrefix = "with") class Named { int id; String own; }
@SuperBuilder(toBuilder = true) class Base { int id; }
@SuperBuilder(toBuilder = true) class Derived extends Base { String own; }
@Builder record Rec(int a, String b) {}
@Value class Val { int id; boolean isOpen; Boolean known; }
@Data(staticConstructor = "of") class Dat<T> { final T it; int more; @NonNull String must; }
@With @AllArgsConstructor class Wither { int id; final String own; }
@Accessors(fluent = true) @Getter @Setter class Fluent { int id; }
@Accessors(chain = true, prefix = "m") @Getter @Setter class Chained { int mId; int other; }
@RequiredArgsConstructor(staticName = "of") @ToString @EqualsAndHashCode class Req { final int id; int more; final int done = 1; }
@Getter(lazy = false) class Lazy { @Getter(lazy = true) private final String big = "x"; private int xIndex, URL; }
@UtilityClass class Util { int twice(int x) { return 2 * x; } }
@Getter @AllArgsConstructor enum Kind { A(1); private final int code; }
@FieldNameConstants class Const { int id; }
class Deleg { @lombok.experimental.Delegate private List<String> all; }
@NoArgsConstructor(access = AccessLevel.PRIVATE, force = true) class Hidden { final int id; }
class Custom { @Builder(access = AccessLevel.PRIVATE) static class In { int id; public static class InBuilder { InBuilder id(int id) { return this; } } } }
@Accessors(prefix = {"f", "m_"}) @Getter @Setter @With @AllArgsConstructor class Prefixes { int fId; int m_own; boolean fIsOpen; int four; @Accessors(fluent = true) int fDeep; @Accessors(prefix = "x") int xOther; }
@Accessors(fluent = true) @Getter @Setter class Mixed { int a; @Accessors(chain = true) int b; }
@Accessors(prefix = "m") @Builder(setterPrefix = "with") class Built { int mId; int other; @Singular java.util.List<String> mNames; }
@Data final class Last { int id; }
