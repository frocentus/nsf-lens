import com.ibm.xsp.library.FacesClassLoader;
import com.ibm.xsp.library.LibraryWrapper;
import com.ibm.xsp.library.XspLibrary;
import com.ibm.xsp.page.compiled.PageToClassNameUtil;
import com.ibm.xsp.page.parse.ComponentElement;
import com.ibm.xsp.page.parse.FacesDeserializer;
import com.ibm.xsp.page.parse.FacesReader;
import com.ibm.xsp.page.translator.LocalePropertyLookup;
import com.ibm.xsp.page.translator.LogicalPage;
import com.ibm.xsp.page.translator.PhysicalPage;
import com.ibm.xsp.page.translator.Translator;
import com.ibm.xsp.registry.FacesProjectImpl;
import com.ibm.xsp.registry.SharableRegistryImpl;
import com.ibm.xsp.registry.config.SimpleRegistryProvider;
import com.ibm.xsp.registry.parse.ConfigParser;
import com.ibm.xsp.registry.parse.ConfigParserFactory;
import java.io.ByteArrayInputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.PrintWriter;
import java.io.StringReader;
import java.io.StringWriter;
import java.net.URL;
import java.net.URLClassLoader;
import java.security.CodeSigner;
import java.security.CodeSource;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.MissingResourceException;
import java.util.Properties;
import java.util.Set;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.stream.Collectors;
import java.util.stream.Stream;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;
import javax.xml.parsers.DocumentBuilder;
import javax.xml.parsers.DocumentBuilderFactory;
import javax.xml.parsers.SAXParserFactory;
import org.eclipse.jdt.core.compiler.batch.BatchCompiler;
import org.w3c.dom.Document;
import org.w3c.dom.Element;
import org.w3c.dom.NodeList;
import org.xml.sax.Attributes;
import org.xml.sax.InputSource;
import org.xml.sax.Locator;
import org.xml.sax.SAXParseException;
import org.xml.sax.helpers.DefaultHandler;

/**
 * Compiles the Java files, XPages and custom controls of a database with the
 * compiler and the XPages libraries of an installed Notes client.
 *
 * <p>{@code XPagesBuild <plugins or folders with them> <class path file> <version> <folder>...}
 *
 * <p>The version is the one of Java for a database without settings for the compiler,
 * such as {@code 1.8}, or {@code own} for the one that runs this program.
 *
 * <p>Each folder has the sources in {@code java}, {@code xpages} and
 * {@code custom-controls}, the other files of the database in {@code files}. The
 * classes are written to {@code classes}. {@code result.txt} has a line for each
 * class, error and new file with texts: {@code class <source> <path>}, {@code error <source>
 * <line> <message>}, {@code language <source> <path>}, separated by tabs. The line is 0 if it is not known.
 *
 * <p>The way from the source of an XPage to Java is the one that the project
 * XPages Bazaar of OpenNTF takes, with the public classes of the XPages runtime.
 */
public class XPagesBuild {
    private static final Pattern SERVICE = Pattern.compile("<service\\b[^>]*>", Pattern.DOTALL);
    private static final Pattern CLASS = Pattern.compile("\\bclass\\s*=\\s*\"([^\"]+)\"");

    /** A text of a page in the Java code. */
    private static final Pattern TEXT =
            Pattern.compile("^\\s*\"((?:[^\"\\\\]++|\\\\.)*+)\", // \\d+ (.*)$", Pattern.MULTILINE);
    /** What is around a text that is not translated. */
    private static final int START = "[| ".length();
    private static final int END = " ]".length();

    private final Path root;
    private final List<String> classPath;
    private final List<XspLibrary> libraries;
    private final String version;
    private final StringBuilder result = new StringBuilder();
    /** Generated Java files with the page from which they are. */
    private final Map<String, String> generated = new HashMap<>();

    private XPagesBuild(
            Path root, List<String> classPath, List<XspLibrary> libraries, String version) {
        this.root = root;
        this.classPath = classPath;
        this.libraries = libraries;
        this.version = version;
    }

    public static void main(String[] args) throws Exception {
        List<XspLibrary> libraries = findLibraries(args[0]);
        String jars = new String(Files.readAllBytes(Paths.get(args[1])), StandardCharsets.UTF_8);
        String own = System.getProperty("java.specification.version");
        String version = args[2].equals("own") ? own : args[2];
        for (int i = 3; i < args.length; i++) {
            List<String> classPath = new ArrayList<>(List.of(jars.split("\n")));
            Path root = Paths.get(args[i]).toAbsolutePath();
            new XPagesBuild(root, classPath, libraries, version).run();
        }
    }

    private void run() throws Exception {
        Path classes = Files.createDirectories(root.resolve("classes"));
        Path java = root.resolve("java");
        // Archives of the database come first, as in the application itself.
        List<String> own = new ArrayList<>();
        for (Path file : files(root.resolve("files"), ".jar")) {
            own.add(file.toString());
        }
        // Of sources that are not in "Code/Java", the database has the classes as files.
        Path others = root.resolve("files/WEB-INF/classes");
        if (Files.isDirectory(others)) {
            own.add(0, others.toString());
        }
        classPath.addAll(0, own);

        // Custom controls can use classes of the project, so these are needed first.
        Path first = Files.createDirectories(root.resolve("first"));
        if (!files(java, ".java").isEmpty()) {
            compile(first, null, java);
        }
        List<URL> urls = new ArrayList<>();
        urls.add(first.toUri().toURL());
        for (String jar : own) {
            urls.add(new File(jar).toURI().toURL());
        }
        List<Path> sources = new ArrayList<>(List.of(java));
        ClassLoader parent = XPagesBuild.class.getClassLoader();
        try (URLClassLoader loader = new Unsigned(urls, parent)) {
            Thread.currentThread().setContextClassLoader(loader);
            translate(loader);
        } finally {
            Thread.currentThread().setContextClassLoader(parent);
        }
        Path pages = root.resolve("generated");
        sources.add(pages);
        sources.removeIf(s -> files(s, ".java").isEmpty());
        if (!sources.isEmpty()) {
            Path log = root.resolve("log.xml");
            compile(classes, log, sources.toArray(new Path[0]));
            report(classes, log);
        }
        Files.write(root.resolve("result.txt"), result.toString().getBytes(StandardCharsets.UTF_8));
    }

    private void translate(ClassLoader loader) throws Exception {
        List<Path> pages = files(root.resolve("xpages"), ".xsp");
        List<Path> controls = files(root.resolve("custom-controls"), ".xsp");
        if (pages.isEmpty() && controls.isEmpty()) {
            return;
        }
        SharableRegistryImpl registry = new SharableRegistryImpl("database");
        FacesProjectImpl project = (FacesProjectImpl) registry.createProject("database");
        for (XspLibrary library : usedLibraries()) {
            SimpleRegistryProvider provider = new SimpleRegistryProvider();
            provider.init(new LibraryWrapper(library.getLibraryId(), library));
            registry.addDepend(provider.getRegistry());
        }
        registry.refreshReferences();
        ConfigParser parser = ConfigParserFactory.getParserInstance();
        FacesClassLoader faces = loader::loadClass;
        for (Path config : files(root.resolve("custom-controls"), ".xsp-config")) {
            String name = relative(config);
            try {
                Document document = parse(Files.readAllBytes(config));
                NodeList uri = document.getElementsByTagName("namespace-uri");
                if (uri.getLength() == 0) {
                    throw new IOException("the properties have no namespace-uri");
                }
                project.register(parser.createFacesLibraryFragment(project, faces,
                        config.getFileName().toString(), document.getDocumentElement(), null, null,
                        uri.item(0).getTextContent().trim()));
            } catch (Exception | LinkageError e) {
                error(name, line(e), message(e));
            }
        }
        registry.refreshReferences();
        Properties settings = properties(root.resolve("files/AppProperties/xspdesign.properties"));
        for (Path page : Stream.concat(pages.stream(), controls.stream()).collect(Collectors.toList())) {
            String name = relative(page);
            String file = page.getFileName().toString();
            boolean isControl = controls.contains(page);
            byte[] data = Files.readAllBytes(page);
            Map<String, LocalePropertyLookup> languages = new LinkedHashMap<>();
            try {
                if ("1".equals(settings.getProperty("xsp.localize"))) {
                    Map<String, String> texts = texts(registry, data, file, isControl, settings);
                    Languages files = new Languages(root, page, settings);
                    files.update(texts)
                            .forEach((language, all) -> languages.put(language, all::getProperty));
                    for (Path changed : files.changed) {
                        line("language", name, relative(changed));
                    }
                }
                String type = PageToClassNameUtil.getClassNameForPage(file);
                String source = translate(registry, data, file, isControl, languages, settings);
                Path target = root.resolve("generated").resolve(type.replace('.', '/') + ".java");
                Files.createDirectories(target.getParent());
                Files.write(target, source.getBytes(StandardCharsets.UTF_8));
                generated.put(relative(target), name);
            } catch (Exception | LinkageError e) {
                int line = line(e);
                if (line == 0) {
                    line = Mistake.line(text(data), message(e), shorter -> {
                        try {
                            byte[] part = shorter.getBytes(StandardCharsets.UTF_8);
                            translate(registry, part, file, isControl, Map.of(), settings);
                            return "";
                        } catch (Exception | LinkageError other) {
                            return message(other);
                        }
                    });
                }
                error(name, line, message(e));
            }
        }
    }

    /** The Java code of a page. */
    private static String translate(
            SharableRegistryImpl registry, byte[] page, String file, boolean isControl,
            Map<String, LocalePropertyLookup> languages, Properties settings) throws Exception {
        Map<String, Object> options = new HashMap<>();
        options.put(FacesDeserializer.OPTION_ALLOW_NAMESPACED_MARKUP_TAGS, true);
        FacesReader reader = new FacesReader(new ByteArrayInputStream(page));
        ComponentElement element = new FacesDeserializer(registry, options).readRoot(reader);
        String type = PageToClassNameUtil.getClassNameForPage(file);
        LogicalPage logical = new LogicalPage(type, file, isControl);
        PhysicalPage physical = new PhysicalPage("", element, "", 0);
        physical.setPropertiesBufferSize(languages.size());
        languages.forEach(physical::addLocalePropertyLookup);
        logical.addMainPage(physical);
        Map<String, Object> how = new HashMap<>();
        how.put(Translator.OPTION_LOCALIZE_COMPUTED_FIELD,
                "1".equals(settings.getProperty("xsp.localizeComputedFieldInlineText")));
        return new Translator(registry, how).translate(logical);
    }

    /**
     * The texts of a page that can be translated, with their keys. Only the translator knows
     * them, so they come from what it makes of them.
     */
    private static Map<String, String> texts(
            SharableRegistryImpl registry, byte[] page, String file, boolean isControl,
            Properties settings) throws Exception {
        Set<String> keys = new LinkedHashSet<>();
        LocalePropertyLookup none = key -> {
            keys.add(key);
            throw new MissingResourceException("no text", "", key);
        };
        String java = translate(registry, page, file, isControl, Map.of("", none), settings);
        Map<String, String> texts = new LinkedHashMap<>();
        Matcher lines = TEXT.matcher(java.substring(Math.max(0, java.indexOf(" s_localeStrs ="))));
        for (String key : keys) {
            if (!lines.find()) {
                throw new IOException("the translator has no text for " + key);
            }
            String text = Languages.unescape(lines.group(1));
            if (!text.equals(Languages.missing("", text.substring(START, text.length() - END)))) {
                throw new IOException("unexpected text for " + key + ": " + text);
            }
            texts.put(key, text.substring(START, text.length() - END));
        }
        return texts;
    }

    /** Empty if there is no such file. */
    static Properties properties(Path file) throws IOException {
        Properties properties = new Properties();
        if (Files.exists(file)) {
            try (InputStream in = Files.newInputStream(file)) {
                properties.load(in);
            }
        }
        return properties;
    }

    /** Those that every application uses, and those that this one names. */
    private List<XspLibrary> usedLibraries() throws IOException {
        Properties properties = properties(root.resolve("files/WEB-INF/xsp.properties"));
        List<XspLibrary> used = new ArrayList<>();
        for (XspLibrary library : libraries) {
            if (library.isGlobalScope()) {
                use(library, used);
            }
        }
        for (String id : properties.getProperty("xsp.library.depends", "").split(",")) {
            if (!id.trim().isEmpty() && !use(id.trim(), used)) {
                error("files/WEB-INF/xsp.properties", 0,
                        "the XPages library " + id.trim() + " is not installed");
            }
        }
        return used;
    }

    private boolean use(String id, List<XspLibrary> used) {
        for (XspLibrary library : libraries) {
            if (library.getLibraryId().equals(id)) {
                use(library, used);
                return true;
            }
        }
        return false;
    }

    /** A library after those on which it depends. */
    private void use(XspLibrary library, List<XspLibrary> used) {
        if (used.contains(library)) {
            return;
        }
        String[] depends = library.getDependencies();
        for (String id : depends == null ? new String[0] : depends) {
            if (!id.equals(library.getLibraryId())) {
                use(id, used);
            }
        }
        if (!used.contains(library)) {
            used.add(library);
        }
    }

    /** With a log, it is the build itself; without one, errors do not matter. */
    private void compile(Path target, Path log, Path... sources) {
        List<String> args = new ArrayList<>();
        Path settings = root.resolve("files/.settings/org.eclipse.jdt.core.prefs");
        if (Files.exists(settings)) {
            Collections.addAll(args, "-properties", settings.toString());
        } else {
            Collections.addAll(args, "-source", version, "-target", version, "-g", "-preserveAllLocals");
        }
        Collections.addAll(args, "-proc:none", "-encoding", "UTF-8", "-nowarn", "-proceedOnError");
        if (log != null) {
            Collections.addAll(args, "-log", log.toString());
        }
        Collections.addAll(args, "-d", target.toString(), "-classpath",
                String.join(File.pathSeparator, classPath));
        for (Path source : sources) {
            args.add(source.toString());
        }
        PrintWriter none = new PrintWriter(new StringWriter());
        BatchCompiler.compile(args.toArray(new String[0]), none, none, null);
    }

    /** Take the classes and errors from the log of the compiler. */
    private void report(Path classes, Path log) throws Exception {
        if (!Files.exists(log)) {
            throw new IOException("the Java compiler did not write a log");
        }
        NodeList sources = parse(Files.readAllBytes(log)).getElementsByTagName("source");
        for (int i = 0; i < sources.getLength(); i++) {
            Element source = (Element) sources.item(i);
            String path = relative(Paths.get(source.getAttribute("path")));
            String name = generated.getOrDefault(path, path);
            NodeList problems = source.getElementsByTagName("problem");
            for (int p = 0; p < problems.getLength(); p++) {
                Element problem = (Element) problems.item(p);
                if (problem.getAttribute("severity").equals("ERROR")) {
                    Element text = (Element) problem.getElementsByTagName("message").item(0);
                    boolean page = generated.containsKey(path);
                    error(name, page ? 0 : Integer.parseInt(problem.getAttribute("line")),
                            (page ? "in the generated Java code: " : "") + text.getAttribute("value"));
                }
            }
            NodeList files = source.getElementsByTagName("classfile");
            for (int c = 0; c < files.getLength(); c++) {
                Path file = Paths.get(((Element) files.item(c)).getAttribute("path"));
                String type = classes.relativize(file.toAbsolutePath()).toString().replace('\\', '/');
                line("class", name, type);
            }
        }
    }

    private void error(String source, int line, String message) {
        line("error", source, String.valueOf(line), message.replaceAll("\\s+", " "));
    }

    private void line(String... fields) {
        result.append(String.join("\t", fields)).append('\n');
    }

    private String relative(Path file) {
        return root.relativize(file.toAbsolutePath()).toString().replace('\\', '/');
    }

    /** Only the XML parser tells the line. */
    private static int line(Throwable e) {
        for (Throwable t = e; t != null; t = t.getCause()) {
            if (t instanceof SAXParseException) {
                return Math.max(0, ((SAXParseException) t).getLineNumber());
            }
        }
        return 0;
    }

    private static String message(Throwable e) {
        Map<String, Boolean> parts = new LinkedHashMap<>();
        for (Throwable t = e; t != null && parts.size() < 5; t = t.getCause()) {
            parts.put(t.getMessage() == null ? t.getClass().getName() : t.getMessage(), true);
        }
        return String.join(": ", parts.keySet());
    }

    private static List<Path> files(Path folder, String end) {
        if (!Files.isDirectory(folder)) {
            return List.of();
        }
        try (Stream<Path> all = Files.walk(folder)) {
            return all.filter(f -> Files.isRegularFile(f) && f.toString().endsWith(end))
                    .sorted().collect(Collectors.toList());
        } catch (IOException e) {
            throw new java.io.UncheckedIOException(e);
        }
    }

    private static Document parse(byte[] xml) throws Exception {
        DocumentBuilderFactory factory = DocumentBuilderFactory.newInstance();
        DocumentBuilder builder = factory.newDocumentBuilder();
        // Do not load anything that the document refers to.
        builder.setEntityResolver((id, uri) -> new InputSource(new StringReader("")));
        builder.setErrorHandler(null);
        return builder.parse(new ByteArrayInputStream(xml));
    }

    /** The XPages libraries that the installed plugins offer. */
    private static List<XspLibrary> findLibraries(String folders) throws IOException {
        List<XspLibrary> found = new ArrayList<>();
        for (String folder : folders.split(File.pathSeparator)) {
            Path place = Paths.get(folder);
            List<Path> plugins = List.of(place);
            if (Files.isDirectory(place) && !Files.exists(place.resolve("META-INF/MANIFEST.MF"))) {
                try (Stream<Path> all = Files.list(place)) {
                    plugins = all.sorted().collect(Collectors.toList());
                }
            }
            for (Path plugin : plugins) {
                addLibraries(pluginFile(plugin), found);
            }
        }
        return found;
    }

    private static void addLibraries(String plugin, List<XspLibrary> found) {
        Matcher services = SERVICE.matcher(plugin);
        while (services.find()) {
            Matcher type = CLASS.matcher(services.group());
            if (!services.group().contains("\"com.ibm.xsp.Library\"") || !type.find()) {
                continue;
            }
            try {
                Class<?> library = Class.forName(type.group(1));
                found.add((XspLibrary) library.getDeclaredConstructor().newInstance());
            } catch (ReflectiveOperationException | LinkageError e) {
                System.err.println(type.group(1) + ": " + e);
            }
        }
    }

    private static String pluginFile(Path plugin) throws IOException {
        if (Files.isDirectory(plugin)) {
            Path file = plugin.resolve("plugin.xml");
            return Files.exists(file) ? text(Files.readAllBytes(file)) : "";
        }
        if (!plugin.toString().endsWith(".jar")) {
            return "";
        }
        try (ZipFile zip = new ZipFile(plugin.toFile())) {
            ZipEntry entry = zip.getEntry("plugin.xml");
            return entry == null ? "" : text(zip.getInputStream(entry).readAllBytes());
        }
    }

    private static String text(byte[] data) {
        return new String(data, StandardCharsets.UTF_8);
    }
}

/** Starts {@link XPagesBuild} with the same arguments. Its classes come from the class path file. */
class Start {
    public static void main(String[] args) throws Exception {
        List<URL> urls = new ArrayList<>();
        urls.add(Start.class.getProtectionDomain().getCodeSource().getLocation());
        for (String path : Files.readString(Paths.get(args[1])).split("\n")) {
            urls.add(new File(path).toURI().toURL());
        }
        ClassLoader loader = new Unsigned(urls, ClassLoader.getPlatformClassLoader());
        Thread.currentThread().setContextClassLoader(loader);
        loader.loadClass("XPagesBuild").getMethod("main", String[].class).invoke(null, (Object) args);
    }
}

/**
 * The files with the texts of a page, such as {@code home.properties} for its own ones and
 * {@code home_de.properties}. As in Designer, the build adds what is new, in the form
 * {@code [de| Save ]}. The new files are in the folder {@code languages}.
 */
class Languages {
    private final Path target;
    private final Path page;
    private final String name;
    private final List<String> languages = new ArrayList<>();
    /** The new files. */
    final List<Path> changed = new ArrayList<>();

    Languages(Path root, Path page, Properties settings) {
        this.page = page;
        target = root.resolve("languages").resolve(root.relativize(page.toAbsolutePath()).getParent());
        name = page.getFileName().toString().replaceFirst("\\.xsp$", "");
        Stream.of(settings.getProperty("xsp.supportedLocales", "").split(","))
                .map(String::trim).distinct().filter(language -> !language.isEmpty())
                .filter(language -> !language.equals(settings.getProperty("xsp.sourceLocale")))
                .forEach(languages::add);
    }

    /** What the translator takes if a text is missing. */
    static String missing(String language, String text) {
        return "[" + language + "| " + text + " ]";
    }

    /** Returns the texts for each language. Those of the page itself are under the empty name. */
    Map<String, Properties> update(Map<String, String> texts) throws IOException {
        Map<String, Properties> all = new LinkedHashMap<>();
        Path own = page.resolveSibling(name + ".properties");
        Properties before = XPagesBuild.properties(own);
        if (texts.isEmpty() && !Files.exists(own)) {
            return all;
        }
        Properties now = new Properties();
        now.putAll(texts);
        write(own, now, texts);
        if (!texts.isEmpty()) {
            all.put("", now);
        }
        // If a control has another name, its text has another key and is still translated.
        Map<String, String> moved = new HashMap<>();
        for (String key : before.stringPropertyNames()) {
            if (!texts.containsKey(key)) {
                moved.put(before.getProperty(key), key);
            }
        }
        for (String language : languages) {
            Path file = page.resolveSibling(name + "_" + language + ".properties");
            Properties old = XPagesBuild.properties(file);
            Properties translated = new Properties();
            texts.forEach((key, text) -> {
                String value = old.getProperty(key);
                if (value == null && !before.containsKey(key) && moved.containsKey(text)) {
                    value = old.getProperty(moved.get(text));
                }
                String source = before.getProperty(key, text);
                if (value == null || value.equals(missing(language, source))) {
                    value = missing(language, text);
                }
                translated.setProperty(key, value);
            });
            write(file, translated, texts);
            if (!texts.isEmpty()) {
                all.put(language, translated);
            }
        }
        return all;
    }

    /** Changes as few lines as possible. */
    private void write(Path file, Properties texts, Map<String, String> order) throws IOException {
        Properties old = XPagesBuild.properties(file);
        if (old.equals(texts)) {
            return;
        }
        List<String> lines = new ArrayList<>();
        Map<String, Boolean> written = new HashMap<>();
        for (String line : logicalLines(file)) {
            Properties one = new Properties();
            one.load(new StringReader(line));
            if (one.isEmpty()) {
                lines.add(line);
                continue;
            }
            String key = one.stringPropertyNames().iterator().next();
            String text = texts.getProperty(key);
            if (text != null && written.put(key, true) == null) {
                lines.add(text.equals(one.getProperty(key)) ? line : line(key, text));
            }
        }
        for (String key : order.keySet()) {
            if (!written.containsKey(key)) {
                lines.add(line(key, texts.getProperty(key)));
            }
        }
        Files.createDirectories(target);
        String text = lines.isEmpty() ? "" : String.join("\n", lines) + "\n";
        Path changed = target.resolve(file.getFileName());
        Files.write(changed, text.getBytes(StandardCharsets.ISO_8859_1));
        this.changed.add(changed);
    }

    /** The lines of a file. Those that continue on the next one are together. */
    private static List<String> logicalLines(Path file) throws IOException {
        List<String> lines = new ArrayList<>();
        if (!Files.exists(file)) {
            return lines;
        }
        StringBuilder open = new StringBuilder();
        for (String line : Files.readAllLines(file, StandardCharsets.ISO_8859_1)) {
            boolean isComment = open.length() == 0 && line.trim().matches("[#!].*");
            open.append(line);
            int end = line.length();
            while (end > 0 && line.charAt(end - 1) == '\\') {
                end--;
            }
            if (!isComment && (line.length() - end) % 2 == 1) {
                open.append('\n');
                continue;
            }
            lines.add(open.toString());
            open.setLength(0);
        }
        if (open.length() > 0) {
            lines.add(open.toString());
        }
        return lines;
    }

    private static String line(String key, String text) {
        return escape(key, true) + "=" + escape(text, false);
    }

    private static String escape(String text, boolean isKey) {
        StringBuilder out = new StringBuilder();
        for (int i = 0; i < text.length(); i++) {
            char c = text.charAt(i);
            int known = "\t\n\r\f".indexOf(c);
            if (known >= 0) {
                out.append('\\').append("tnrf".charAt(known));
            } else if (c == ' ' && (isKey || i == 0) || "\\:=#!".indexOf(c) >= 0) {
                out.append('\\').append(c);
            } else if (c < ' ' || c > '~') {
                out.append(String.format("\\u%04X", (int) c));
            } else {
                out.append(c);
            }
        }
        return out.toString();
    }

    /** The text of a literal in Java. */
    static String unescape(String text) {
        StringBuilder out = new StringBuilder();
        for (int i = 0; i < text.length(); i++) {
            char c = text.charAt(i);
            if (c != '\\') {
                out.append(c);
                continue;
            }
            c = text.charAt(++i);
            int known = "tnrfb".indexOf(c);
            if (c == 'u') {
                out.append((char) Integer.parseInt(text.substring(i + 1, i + 5), 16));
                i += 4;
            } else {
                out.append(known >= 0 ? "\t\n\r\f\b".charAt(known) : c);
            }
        }
        return out.toString();
    }
}

/** Finds the line of a mistake in a page, as the translator does not tell it. */
class Mistake extends DefaultHandler {
    /** Returns the message about a page, or nothing if it is right. */
    interface Translation {
        String message(String page);
    }

    private static class Tag {
        String name;
        Tag parent;
        int start;
        int inner;
        int end;
        boolean isFirst = true;
        boolean hasTags;
    }

    private final String page;
    private final List<Integer> lines = new ArrayList<>(List.of(0));
    private final List<Tag> ended = new ArrayList<>();
    private Locator place;
    private Tag open;

    private Mistake(String page) {
        this.page = page;
        for (int i = 0; i < page.length(); i++) {
            if (page.charAt(i) == '\n') {
                lines.add(i + 1);
            }
        }
    }

    /**
     * The translator stops at the first mistake. So the page is cut off behind the first tag
     * with which there is the same message. Returns 0 if this does not work.
     */
    static int line(String page, String message, Translation translation) {
        Mistake mistake = new Mistake(page);
        try {
            SAXParserFactory.newInstance().newSAXParser()
                    .parse(new InputSource(new StringReader(page)), mistake);
        } catch (Exception e) {
            return 0;
        }
        List<Tag> tags = mistake.ended;
        int from = 0;
        int to = tags.size() - 1;
        while (from < to) {
            int middle = (from + to) / 2;
            Tag tag = tags.get(middle);
            if (message.equals(translation.message(mistake.until(tag.end, tag.parent)))) {
                to = middle;
            } else {
                from = middle + 1;
            }
        }
        Tag tag = tags.get(from);
        // It can also be in the tag around it, if this one is the first inside.
        while (tag.isFirst && tag.parent != null
                && message.equals(translation.message(mistake.until(tag.parent.inner, tag.parent)))) {
            tag = tag.parent;
        }
        return mistake.lineIn(tag, message);
    }

    private String until(int end, Tag around) {
        StringBuilder text = new StringBuilder(page.substring(0, end));
        for (Tag tag = around; tag != null; tag = tag.parent) {
            text.append("</").append(tag.name).append('>');
        }
        return text.toString();
    }

    /** The line of the attribute that the message names, or of the tag. */
    private int lineIn(Tag tag, String message) {
        int at = tag.start;
        Matcher names = Pattern.compile("\\s([\\w:.-]+)\\s*=\\s*(\"[^\"]*\"|'[^']*')")
                .matcher(page.substring(tag.start, tag.inner));
        while (names.find()) {
            if (message.contains(" property " + names.group(1) + " ")
                    || message.contains(" property " + names.group(1) + ".")) {
                at = tag.start + names.start(1);
                break;
            }
        }
        int line = Collections.binarySearch(lines, at);
        return line < 0 ? -line - 1 : line + 1;
    }

    private int offset() {
        return lines.get(place.getLineNumber() - 1) + place.getColumnNumber() - 1;
    }

    @Override
    public void setDocumentLocator(Locator locator) {
        place = locator;
    }

    @Override
    public void startElement(String uri, String local, String name, Attributes attributes) {
        Tag tag = new Tag();
        tag.name = name;
        tag.parent = open;
        tag.inner = offset();
        tag.start = page.lastIndexOf("<" + name, tag.inner);
        if (open != null) {
            tag.isFirst = !open.hasTags;
            open.hasTags = true;
        }
        open = tag;
    }

    @Override
    public void endElement(String uri, String local, String name) {
        open.end = offset();
        ended.add(open);
        open = open.parent;
    }

    @Override
    public InputSource resolveEntity(String id, String uri) {
        // Do not load anything that the page refers to.
        return new InputSource(new StringReader(""));
    }
}

/**
 * Loads classes without their signatures. In OSGi, each plugin has a class loader. Here
 * they share one, where the classes of a package could not come from a signed and from an
 * unsigned archive.
 */
class Unsigned extends URLClassLoader {
    Unsigned(List<URL> urls, ClassLoader parent) {
        super(urls.toArray(new URL[0]), parent);
    }

    @Override
    protected Class<?> findClass(String name) throws ClassNotFoundException {
        String path = name.replace('.', '/') + ".class";
        URL place = findResource(path);
        if (place == null) {
            throw new ClassNotFoundException(name);
        }
        try (InputStream in = place.openStream()) {
            byte[] data = in.readAllBytes();
            String from = place.toString();
            from = from.substring(0, from.length() - path.length());
            if (from.startsWith("jar:")) {
                from = from.substring(4, from.length() - 2);
            }
            CodeSource source = new CodeSource(new URL(from), (CodeSigner[]) null);
            return defineClass(name, data, 0, data.length, source);
        } catch (IOException e) {
            throw new ClassNotFoundException(name, e);
        }
    }
}
