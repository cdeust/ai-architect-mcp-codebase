import java.io.PrintStream;
import java.util.ArrayList;
import java.util.List;
import java.util.Set;
import java.util.TreeMap;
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
 * (src/resolver/calls/java_types/java_api.tsv.zst): one line per type, "name, tab, Java declaration without bodies".
 * Every type name in it is fully qualified. The names and the signatures come from the public
 * javax.lang.model interface of the compiler; no method body and no documentation is read.
 * Usage: java ApiTable.java > java_api.tsv
 */
public final class ApiTable {
    private static final Set<Modifier> VISIBLE = Set.of(Modifier.PUBLIC, Modifier.PROTECTED);
    private final Elements elements;
    private final Types types;
    private final TreeMap<String, String> lines = new TreeMap<>();

    private ApiTable(Elements elements, Types types) {
        this.elements = elements;
        this.types = types;
    }

    public static void main(String[] args) throws Exception {
        JavaCompiler compiler = ToolProvider.getSystemJavaCompiler();
        var task = (com.sun.source.util.JavacTask) compiler.getTask(null, null, null, List.of("--add-modules", "ALL-SYSTEM"), List.of("java.lang.Object"), null);
        task.analyze();
        var table = new ApiTable(task.getElements(), task.getTypes());
        for (ModuleElement module : table.elements.getAllModuleElements()) {
            if (module.getQualifiedName().toString().startsWith("java.")) {
                table.module(module);
            }
        }
        var out = new PrintStream(System.out, false, "UTF-8");
        table.lines.forEach((name, text) -> out.print(name + "\t" + text + "\n"));
        out.flush();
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
        members(e, text);
        lines.put(e.getQualifiedName().toString(), text.append("}").toString());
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

    private void members(TypeElement e, StringBuilder text) {
        for (Element m : e.getKind().isInterface() ? e.getEnclosedElements() : withHidden(e)) {
            if (!visible(m)) {
                continue;
            }
            if (m instanceof VariableElement field) {
                text.append(modifiers(field)).append(name(field.asType())).append(' ').append(field.getSimpleName()).append(';');
            } else if (m instanceof ExecutableElement method && !inherited(e, method)) {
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
            return v.asElement().getSimpleName().toString();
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
