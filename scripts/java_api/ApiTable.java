import java.io.PrintStream;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Set;
import java.util.TreeMap;
import java.util.TreeSet;
import java.util.stream.Collectors;
import javax.lang.model.element.Element;
import javax.lang.model.element.ElementKind;
import javax.lang.model.element.ExecutableElement;
import javax.lang.model.element.Modifier;
import javax.lang.model.element.ModuleElement;
import javax.lang.model.element.PackageElement;
import javax.lang.model.element.TypeElement;
import javax.lang.model.element.TypeParameterElement;
import javax.lang.model.element.VariableElement;
import javax.lang.model.type.ArrayType;
import javax.lang.model.type.DeclaredType;
import javax.lang.model.type.ExecutableType;
import javax.lang.model.type.IntersectionType;
import javax.lang.model.type.TypeKind;
import javax.lang.model.type.TypeMirror;
import javax.lang.model.type.TypeVariable;
import javax.lang.model.type.WildcardType;
import javax.lang.model.util.Elements;
import javax.lang.model.util.Types;
import javax.tools.JavaCompiler;
import javax.tools.ToolProvider;

/**
 * Writes the declarations of the public Java SE API that the Java type resolver reads
 * (src/resolver/calls/java_types/java_api.tsv.zst): one line per type, "name, tab, Java declaration without bodies, tab,
 * ages". Every type name in it is fully qualified. The names and the signatures come from the public
 * javax.lang.model interface of the compiler; no method body and no documentation is read.
 *
 * <p>The ages say what the releases 8 to 20 have of it, which the compiler reads with --release. They are separated by
 * spaces: "t9" for a type that came with 9, "m3=9" for its fourth method or constructor, "f0=11" for its first field,
 * "^java.lang.Comparable=11" for an older supertype that it has since 11, "-stop=10" for a member of that name that 10
 * was the last to have as it was. What is as old as its type has no age, and what 8 has neither. An interface has methods with a
 * body since 8 (JLS 8, 9.4.3).
 * Usage, with a JDK 21: java ApiTable.java > java_api.tsv && zstd --ultra -22 --no-check java_api.tsv
 */
public final class ApiTable {
    private static final int OLDEST = 8;
    private static final int NEWEST = 21;
    private static final Set<Modifier> VISIBLE = Set.of(Modifier.PUBLIC, Modifier.PROTECTED);
    private final Elements elements;
    private final Types types;
    private boolean isKey;
    private final TreeMap<String, Line> lines = new TreeMap<>();

    private ApiTable(Elements elements, Types types) {
        this.elements = elements;
        this.types = types;
    }

    public static void main(String[] args) throws Exception {
        var table = of(List.of("--add-modules", "ALL-SYSTEM"));
        for (ModuleElement module : table.elements.getAllModuleElements()) {
            if (module.getQualifiedName().toString().startsWith("java.")) {
                table.module(module);
            }
        }
        for (int release = NEWEST - 1; release >= OLDEST; release--) {
            var before = of(List.of("--release", "" + release));
            for (var line : table.lines.entrySet()) {
                line.getValue().compare(release, before.shape(line.getKey()));
            }
        }
        var out = new PrintStream(System.out, false, "UTF-8");
        table.lines.forEach((name, line) -> out.print(name + "\t" + line.text + "\t" + line.ages(table.lines) + "\n"));
        out.flush();
    }

    private static ApiTable of(List<String> options) throws Exception {
        JavaCompiler compiler = ToolProvider.getSystemJavaCompiler();
        var task = (com.sun.source.util.JavacTask) compiler.getTask(null, null, null, options, List.of("java.lang.Object"), null);
        task.analyze();
        return new ApiTable(task.getElements(), task.getTypes());
    }

    /** What one release has of a type. */
    private static final class Shape {
        /** Every method and field that it has, its own and those that it inherits, as {@link #key} writes them. */
        final Set<String> members = new TreeSet<>();
        /** Those of them that no supertype with a name declares. */
        final Set<String> own = new TreeSet<>();
        final Set<String> supertypes = new TreeSet<>();
    }

    /** One type of the newest release, and the first release from which each part of it is there without a break. */
    private static final class Line {
        final String text;
        final Shape shape;
        /** The parts in the order of the text: "m0", "f0" and what {@link #key} writes of each. */
        final TreeMap<String, String> parts = new TreeMap<>(Comparator.comparing((String it) -> it.charAt(0)).thenComparing(it -> Integer.parseInt(it.substring(1))));
        final TreeMap<String, Integer> since = new TreeMap<>();
        final TreeMap<String, Integer> last = new TreeMap<>();
        final Set<String> withBody = new TreeSet<>();
        int born = NEWEST;

        Line(String text, Shape shape) {
            this.text = text;
            this.shape = shape;
        }

        void compare(int release, Shape before) {
            if (before == null) {
                return;
            }
            if (born == release + 1) {
                born = release;
            }
            var now = new TreeSet<>(shape.members);
            now.addAll(shape.supertypes);
            var then = new TreeSet<>(before.members);
            then.addAll(before.supertypes);
            for (String it : now) {
                if (then.contains(it) && since.getOrDefault(it, NEWEST) == release + 1) {
                    since.put(it, release);
                }
            }
            for (String it : before.own) {
                if (!now.contains(it)) {
                    String head = it.replaceFirst("\\(.*", "");
                    last.putIfAbsent(head.substring(head.lastIndexOf(' ') + 1), release);
                }
            }
        }

        String ages(TreeMap<String, Line> all) {
            var found = new ArrayList<String>();
            if (born > OLDEST) {
                found.add("t" + born);
            }
            parts.forEach((place, key) -> {
                int age = since.getOrDefault(key, NEWEST);
                if (age > born || age == OLDEST && withBody.contains(place)) {
                    found.add(place + "=" + age);
                }
            });
            for (String it : shape.supertypes) {
                int age = since.getOrDefault(it, NEWEST);
                // What names a supertype that came with this age has it.
                if (age > Math.max(born, all.get(it.substring(1)).born)) {
                    found.add(it + "=" + age);
                }
            }
            last.forEach((name, release) -> found.add("-" + name + "=" + release));
            return String.join(" ", found);
        }
    }

    /** What this release has of the type of that name; null for none that a program can name. */
    private Shape shape(String name) {
        TypeElement e = elements.getTypeElement(name);
        return e == null || !visible(e) ? null : shape(e);
    }

    private Shape shape(TypeElement e) {
        var found = new Shape();
        for (Element m : elements.getAllMembers(e)) {
            if (visible(m) && (m instanceof VariableElement || m instanceof ExecutableElement)) {
                String key = key(e, m);
                found.members.add(key);
                var owner = (TypeElement) m.getEnclosingElement();
                if (owner == e || !visible(owner)) {
                    found.own.add(key);
                }
            }
        }
        above(e.asType(), found.supertypes);
        return found;
    }

    private void above(TypeMirror type, Set<String> found) {
        for (TypeMirror up : types.directSupertypes(type)) {
            if (visible(((DeclaredType) up).asElement())) {
                found.add("^" + ((TypeElement) ((DeclaredType) up).asElement()).getQualifiedName());
            }
            above(up, found);
        }
    }

    /** A member as the types of a program see it: its access, its signature and its result, each variable by its place. */
    private String key(TypeElement owner, Element m) {
        isKey = true;
        String access = (m.getModifiers().contains(Modifier.PUBLIC) ? "" : "protected ") + (m.getModifiers().contains(Modifier.STATIC) ? "static " : "");
        TypeMirror seen = types.asMemberOf((DeclaredType) owner.asType(), m);
        String text;
        if (m instanceof ExecutableElement method) {
            var type = (ExecutableType) seen;
            text = parameters(method.getTypeParameters()) + name(type.getReturnType()) + (method.isVarArgs() ? " ... " : " ")
                    + method.getSimpleName() + "(" + join(type.getParameterTypes()) + ")";
        } else {
            text = name(seen) + " " + m.getSimpleName();
        }
        isKey = false;
        return access + text;
    }

    private void module(ModuleElement module) {
        for (var directive : module.getDirectives()) {
            if (directive instanceof ModuleElement.ExportsDirective exports && exports.getTargetModules() == null) {
                PackageElement pkg = exports.getPackage();
                pkg.getEnclosedElements().forEach(e -> type((TypeElement) e));
            }
        }
    }

    private static boolean visible(Element e) {
        return e.getModifiers().stream().anyMatch(VISIBLE::contains);
    }

    private void type(TypeElement e) {
        if (!visible(e)) {
            return;
        }
        var text = new StringBuilder();
        boolean isInterface = e.getKind().isInterface();
        text.append(modifiers(e)).append(isInterface ? "interface " : "class ").append(e.getSimpleName());
        text.append(parameters(e.getTypeParameters()));
        if (!isInterface && e.getSuperclass().getKind() != TypeKind.NONE) {
            TypeMirror up = visibleSuper(e.getSuperclass());
            text.append(" extends ").append(name(up));
        }
        List<TypeMirror> interfaces = interfaces(e);
        if (!interfaces.isEmpty()) {
            text.append(isInterface ? " extends " : " implements ").append(join(interfaces));
        }
        text.append("{");
        var parts = new ArrayList<Element>();
        members(e, text, parts);
        var line = new Line(text.append("}").toString(), shape(e));
        int fields = 0;
        int methods = 0;
        for (Element it : parts) {
            String place = it instanceof VariableElement ? "f" + fields++ : "m" + methods++;
            line.parts.put(place, key(e, it));
            if (isInterface && place.startsWith("m") && !it.getModifiers().contains(Modifier.ABSTRACT)) {
                line.withBody.add(place);
            }
        }
        lines.put(e.getQualifiedName().toString(), line);
        e.getEnclosedElements().stream().filter(m -> m instanceof TypeElement).forEach(m -> type((TypeElement) m));
    }

    /** The nearest superclass that a program can name. */
    private TypeMirror visibleSuper(TypeMirror up) {
        TypeMirror at = up;
        while (!visible(((DeclaredType) at).asElement())) {
            at = types.directSupertypes(at).get(0);
        }
        return at;
    }

    /** The interfaces of the type, with those of the superclasses that a program cannot name, in the variables of the type. */
    private List<TypeMirror> interfaces(TypeElement e) {
        var found = new ArrayList<TypeMirror>(e.getInterfaces());
        TypeMirror at = e.getSuperclass();
        while (at.getKind() != TypeKind.NONE && !visible(((DeclaredType) at).asElement())) {
            var above = types.directSupertypes(at);
            found.addAll(above.subList(1, above.size()));
            at = above.get(0);
        }
        return found.stream().filter(t -> visible(((DeclaredType) t).asElement())).toList();
    }

    private void members(TypeElement e, StringBuilder text, List<Element> parts) {
        for (Element m : e.getKind().isInterface() ? e.getEnclosedElements() : withHidden(e)) {
            if (!visible(m)) {
                continue;
            }
            if (m instanceof VariableElement field) {
                parts.add(m);
                text.append(modifiers(field)).append(name(field.asType())).append(' ').append(field.getSimpleName()).append(';');
            } else if (m instanceof ExecutableElement method && !inherited(e, method)) {
                parts.add(m);
                method(e, method, text);
            }
        }
    }

    /** The members of the type and those it inherits from a superclass that a program cannot name. */
    private List<Element> withHidden(TypeElement e) {
        var found = new ArrayList<Element>(e.getEnclosedElements());
        TypeMirror at = e.getSuperclass();
        while (at.getKind() != TypeKind.NONE && !visible(((DeclaredType) at).asElement())) {
            for (Element m : ((DeclaredType) at).asElement().getEnclosedElements()) {
                if (m.getKind() == ElementKind.METHOD) {
                    found.add(m);
                }
            }
            at = types.directSupertypes(at).get(0);
        }
        return found;
    }

    /** True when a supertype declares the same method with the same result: the line would say nothing new. */
    private boolean inherited(TypeElement owner, ExecutableElement method) {
        if (method.getKind() != ElementKind.METHOD || method.getModifiers().contains(Modifier.STATIC) || method.getEnclosingElement() != owner) {
            return false;
        }
        boolean isAbstract = method.getModifiers().contains(Modifier.ABSTRACT);
        for (TypeMirror up : types.directSupertypes(owner.asType())) {
            for (Element m : elements.getAllMembers((TypeElement) ((DeclaredType) up).asElement())) {
                if (m instanceof ExecutableElement above && above.getSimpleName().equals(method.getSimpleName())
                        && visible(above.getEnclosingElement())
                        && above.getModifiers().contains(Modifier.ABSTRACT) == isAbstract
                        && elements.overrides(method, above, owner)
                        && types.isSameType(method.getReturnType(), ((ExecutableType) types.asMemberOf((DeclaredType) up, above)).getReturnType())) {
                    return true;
                }
            }
        }
        return false;
    }

    private void method(TypeElement owner, ExecutableElement method, StringBuilder text) {
        // One of a superclass that a program cannot name is written in the variables of the type that inherits it.
        var type = (ExecutableType) types.asMemberOf((DeclaredType) owner.asType(), method);
        text.append(modifiers(method)).append(parameters(method.getTypeParameters()));
        if (method.getKind() == ElementKind.CONSTRUCTOR) {
            text.append(owner.getSimpleName());
        } else {
            text.append(name(type.getReturnType())).append(' ').append(method.getSimpleName());
        }
        var params = new ArrayList<String>();
        int last = method.getParameters().size() - 1;
        for (int i = 0; i <= last; i++) {
            TypeMirror t = type.getParameterTypes().get(i);
            boolean rest = i == last && method.isVarArgs();
            params.add((rest ? name(((ArrayType) t).getComponentType()) + "..." : name(t)) + " a" + i);
        }
        // The grammar gives a constructor a body.
        text.append('(').append(String.join(",", params)).append(method.getKind() == ElementKind.CONSTRUCTOR ? "){}" : ");");
    }

    private static String modifiers(Element e) {
        return e.getModifiers().stream()
                .filter(m -> m == Modifier.PROTECTED || m == Modifier.STATIC || m == Modifier.ABSTRACT || m == Modifier.DEFAULT || m == Modifier.PUBLIC || m == Modifier.FINAL && e instanceof TypeElement)
                .map(m -> m + " ").collect(Collectors.joining());
    }

    private String parameters(List<? extends TypeParameterElement> parameters) {
        if (parameters.isEmpty()) {
            return "";
        }
        return parameters.stream().map(p -> {
            String bounds = p.getBounds().stream().map(this::name).collect(Collectors.joining(" & "));
            return p.getSimpleName() + (bounds.equals("java.lang.Object") ? "" : " extends " + bounds);
        }).collect(Collectors.joining(",", "<", ">"));
    }

    private String join(List<? extends TypeMirror> list) {
        return list.stream().map(this::name).collect(Collectors.joining(","));
    }

    private String name(TypeMirror t) {
        if (t instanceof ArrayType array) {
            return name(array.getComponentType()) + "[]";
        }
        if (t instanceof TypeVariable v) {
            var variable = (TypeParameterElement) v.asElement();
            Element of = variable.getGenericElement();
            if (isKey && of instanceof ExecutableElement method) {
                return "#" + method.getTypeParameters().indexOf(variable);
            }
            return isKey ? "##" + ((TypeElement) of).getTypeParameters().indexOf(variable) : variable.getSimpleName().toString();
        }
        if (t instanceof WildcardType w) {
            return w.getExtendsBound() != null ? "? extends " + name(w.getExtendsBound())
                    : w.getSuperBound() != null ? "? super " + name(w.getSuperBound()) : "?";
        }
        if (t instanceof IntersectionType i) {
            return name(i.getBounds().get(0));
        }
        if (t instanceof DeclaredType d) {
            String written = ((TypeElement) d.asElement()).getQualifiedName().toString();
            return d.getTypeArguments().isEmpty() ? written : written + "<" + join(d.getTypeArguments()) + ">";
        }
        return t.getKind().toString().toLowerCase(java.util.Locale.ROOT);
    }
}
