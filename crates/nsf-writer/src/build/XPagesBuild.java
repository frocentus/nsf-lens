import com.ibm.xsp.library.FacesClassLoader;
import com.ibm.xsp.library.LibraryWrapper;
import com.ibm.xsp.library.XspLibrary;
import com.ibm.xsp.page.compiled.PageToClassNameUtil;
import com.ibm.xsp.page.parse.ComponentElement;
import com.ibm.xsp.page.parse.FacesDeserializer;
import com.ibm.xsp.page.parse.FacesReader;
import com.ibm.xsp.page.translator.LogicalPage;
import com.ibm.xsp.page.translator.PhysicalPage;
import com.ibm.xsp.page.translator.Translator;
import com.ibm.xsp.registry.FacesProjectImpl;
import com.ibm.xsp.registry.SharableRegistryImpl;
import com.ibm.xsp.registry.config.SimpleRegistryProvider;
import com.ibm.xsp.registry.parse.ConfigParser;
import com.ibm.xsp.registry.parse.ConfigParserFactory;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.PrintWriter;
import java.io.StringReader;
import java.io.StringWriter;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Properties;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.stream.Collectors;
import java.util.stream.Stream;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;
import javax.xml.parsers.DocumentBuilder;
import javax.xml.parsers.DocumentBuilderFactory;
import org.eclipse.jdt.core.compiler.batch.BatchCompiler;
import org.w3c.dom.Document;
import org.w3c.dom.Element;
import org.w3c.dom.NodeList;
import org.xml.sax.InputSource;
import org.xml.sax.SAXParseException;

/**
 * Compiles the Java files, XPages and custom controls of a database with the
 * compiler and the XPages libraries of an installed Notes client.
 *
 * <p>{@code XPagesBuild <plugin folders> <class path file> <version> <folder>...}
 *
 * <p>The version is the one of Java for a database without settings for the compiler,
 * such as {@code 1.8}, or {@code own} for the one that runs this program.
 *
 * <p>Each folder has the sources in {@code java}, {@code xpages} and
 * {@code custom-controls}, the other files of the database in {@code files}. The
 * classes are written to {@code classes}. {@code result.txt} has a line for each
 * class and error: {@code class <source> <path>}, {@code error <source> <line>
 * <message>}, separated by tabs. The line is 0 if it is not known.
 *
 * <p>The way from the source of an XPage to Java is the one that the project
 * XPages Bazaar of OpenNTF takes, with the public classes of the XPages runtime.
 */
public class XPagesBuild {
    private static final Pattern SERVICE = Pattern.compile("<service\\b[^>]*>", Pattern.DOTALL);
    private static final Pattern CLASS = Pattern.compile("\\bclass\\s*=\\s*\"([^\"]+)\"");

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
        try (URLClassLoader loader = new URLClassLoader(urls.toArray(new URL[0]), parent)) {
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
        for (Path page : Stream.concat(pages.stream(), controls.stream()).collect(Collectors.toList())) {
            String name = relative(page);
            String file = page.getFileName().toString();
            try (InputStream in = Files.newInputStream(page)) {
                String type = PageToClassNameUtil.getClassNameForPage(file);
                Map<String, Object> options = new HashMap<>();
                options.put(FacesDeserializer.OPTION_ALLOW_NAMESPACED_MARKUP_TAGS, true);
                ComponentElement element =
                        new FacesDeserializer(registry, options).readRoot(new FacesReader(in));
                LogicalPage logical = new LogicalPage(type, file, controls.contains(page));
                logical.addMainPage(new PhysicalPage("", element, "", 0));
                String source = new Translator(registry, new HashMap<>()).translate(logical);
                Path target = root.resolve("generated").resolve(type.replace('.', '/') + ".java");
                Files.createDirectories(target.getParent());
                Files.write(target, source.getBytes(StandardCharsets.UTF_8));
                generated.put(relative(target), name);
            } catch (Exception | LinkageError e) {
                error(name, line(e), message(e));
            }
        }
    }

    /** Those that every application uses, and those that this one names. */
    private List<XspLibrary> usedLibraries() throws IOException {
        Path file = root.resolve("files/WEB-INF/xsp.properties");
        Properties properties = new Properties();
        if (Files.exists(file)) {
            try (InputStream in = Files.newInputStream(file)) {
                properties.load(in);
            }
        }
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
        return builder.parse(new java.io.ByteArrayInputStream(xml));
    }

    /** The XPages libraries that the installed plugins offer. */
    private static List<XspLibrary> findLibraries(String folders) throws IOException {
        List<XspLibrary> found = new ArrayList<>();
        for (String folder : folders.split(File.pathSeparator)) {
            List<Path> plugins;
            try (Stream<Path> all = Files.list(Paths.get(folder))) {
                plugins = all.sorted().collect(Collectors.toList());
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
