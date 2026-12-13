import java.awt.Color;
import java.awt.image.BufferedImage;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;
import java.util.zip.ZipOutputStream;
import javax.imageio.ImageIO;

// The only program the Android diagnostic launches. No game files or network.
public class RuntimeSmoke {
    public static void main(String[] args) throws Exception {
        if (Runtime.version().feature() != 25 || args.length != 1
                || !Files.isSameFile(Path.of(System.getProperty("java.home")), Path.of(args[0]))) {
            throw new IllegalStateException("Java version or runtime location");
        }
        var image = new BufferedImage(1, 1, BufferedImage.TYPE_INT_RGB);
        image.setRGB(0, 0, Color.ORANGE.getRGB());
        var png = new ByteArrayOutputStream();
        if (!ImageIO.write(image, "png", png)) throw new IllegalStateException("PNG encoder");
        var zip = new ByteArrayOutputStream();
        try (var out = new ZipOutputStream(zip)) {
            out.putNextEntry(new ZipEntry("probe.png"));
            png.writeTo(out);
        }
        try (var in = new ZipInputStream(new ByteArrayInputStream(zip.toByteArray()))) {
            if (!"probe.png".equals(in.getNextEntry().getName())
                    || ImageIO.read(in).getRGB(0, 0) != Color.ORANGE.getRGB()) {
                throw new IllegalStateException("PNG inside ZIP did not round-trip");
            }
        }
        System.out.println("HORIZON_JAVA_25_ZIP_PNG_OK");
    }
}
